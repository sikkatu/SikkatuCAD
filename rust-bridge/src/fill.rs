// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Regions made of closed loops: hatch boundaries and glyph outlines. The loops of a region follow the even-odd
//! rule (a loop inside one loop is a hole, a loop inside that hole is an island again), whatever their winding.
//! `triangulate` turns a region into triangles for the raster `view`; the screen of the app fills the same loops
//! as one path with the even-odd rule.

/// A closed loop of 2D points; the closing edge from the last to the first point is implied.
pub type Loop = Vec<[f64; 2]>;

/// Hard limits that keep a damaged drawing from stalling the triangulation.
pub const MAX_LOOPS: usize = 4000;
pub const MAX_VERTICES: usize = 250_000;

/// The loop without a repeated closing point and without consecutive duplicates.
pub fn cleaned(l: &[[f64; 2]]) -> Loop {
    let mut out: Loop = Vec::with_capacity(l.len());
    for p in l {
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        if out.last().is_none_or(|q| (q[0] - p[0]).abs() > 1e-12 || (q[1] - p[1]).abs() > 1e-12) {
            out.push(*p);
        }
    }
    while out.len() > 1 {
        let (a, b) = (out[0], out[out.len() - 1]);
        if (a[0] - b[0]).abs() <= 1e-12 && (a[1] - b[1]).abs() <= 1e-12 {
            out.pop();
        } else {
            break;
        }
    }
    out
}

/// Signed area (positive for counter-clockwise).
pub fn signed_area(l: &[[f64; 2]]) -> f64 {
    let n = l.len();
    let mut s = 0.0;
    for i in 0..n {
        let (a, b) = (l[i], l[(i + 1) % n]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// Point in one loop (ray casting; a point exactly on the border may go either way).
pub fn point_in_loop(p: [f64; 2], l: &[[f64; 2]]) -> bool {
    let n = l.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (l[i], l[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Point in the region (even-odd over all loops).
pub fn point_in_region(p: [f64; 2], loops: &[Loop]) -> bool {
    loops.iter().filter(|l| point_in_loop(p, l)).count() % 2 == 1
}

/// How many other loops contain each loop (tested at one vertex of the loop).
pub fn depths(loops: &[Loop]) -> Vec<usize> {
    (0..loops.len())
        .map(|i| {
            let probe = loops[i].first().copied().unwrap_or([0.0, 0.0]);
            (0..loops.len()).filter(|&j| j != i && point_in_loop(probe, &loops[j])).count()
        })
        .collect()
}

/// Triangles of a region: the vertices (x, y) and the indices, three per triangle. `None` when the region is too
/// big for the limits or has no area.
pub fn triangulate(loops: &[Loop]) -> Option<(Vec<[f64; 2]>, Vec<u32>)> {
    let loops: Vec<Loop> = loops.iter().map(|l| cleaned(l)).filter(|l| l.len() >= 3).collect();
    if loops.is_empty() || loops.len() > MAX_LOOPS || loops.iter().map(Vec::len).sum::<usize>() > MAX_VERTICES {
        return None;
    }
    let depth = depths(&loops);
    let mut verts: Vec<[f64; 2]> = Vec::new();
    let mut tris: Vec<u32> = Vec::new();
    for (i, outer) in loops.iter().enumerate() {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        // the holes of this outer loop: loops one level deeper that lie inside it (the nearest outer one)
        let holes: Vec<&Loop> = (0..loops.len())
            .filter(|&j| {
                depth[j] == depth[i] + 1 && point_in_loop(loops[j][0], outer) && {
                    // the smallest outer loop around the hole is this one
                    !(0..loops.len()).any(|k| {
                        k != i && depth[k] == depth[i] && signed_area(&loops[k]).abs() < signed_area(outer).abs() && point_in_loop(loops[j][0], &loops[k])
                    })
                }
            })
            .map(|j| &loops[j])
            .collect();
        let mut flat: Vec<f64> = Vec::with_capacity((outer.len() + holes.iter().map(|h| h.len()).sum::<usize>()) * 2);
        let mut hole_at: Vec<usize> = Vec::new();
        for p in outer {
            flat.extend_from_slice(p);
        }
        for h in &holes {
            hole_at.push(flat.len() / 2);
            for p in h.iter() {
                flat.extend_from_slice(p);
            }
        }
        let Ok(idx) = earcutr::earcut(&flat, &hole_at, 2) else {
            continue;
        };
        let base = verts.len() as u32;
        for c in flat.chunks_exact(2) {
            verts.push([c[0], c[1]]);
        }
        tris.extend(idx.iter().map(|&k| base + k as u32));
    }
    if tris.is_empty() {
        None
    } else {
        Some((verts, tris))
    }
}

/// Area of a region by the even-odd rule: outer loops minus holes plus islands, by nesting depth.
pub fn region_area(loops: &[Loop]) -> f64 {
    let loops: Vec<Loop> = loops.iter().map(|l| cleaned(l)).filter(|l| l.len() >= 3).collect();
    let depth = depths(&loops);
    loops
        .iter()
        .enumerate()
        .map(|(i, l)| if depth[i].is_multiple_of(2) { signed_area(l).abs() } else { -signed_area(l).abs() })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, s: f64) -> Loop {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    fn tri_area(v: &[[f64; 2]], t: &[u32]) -> f64 {
        t.chunks_exact(3)
            .map(|c| {
                let (a, b, d) = (v[c[0] as usize], v[c[1] as usize], v[c[2] as usize]);
                ((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn a_square_with_a_hole_has_the_area_of_the_ring() {
        let loops = vec![square(0.0, 0.0, 10.0), square(3.0, 3.0, 4.0)];
        let (v, t) = triangulate(&loops).unwrap();
        assert!((tri_area(&v, &t) - 84.0).abs() < 1e-9);
        assert!((region_area(&loops) - 84.0).abs() < 1e-9);
    }

    #[test]
    fn winding_does_not_matter_and_islands_count_again() {
        let mut hole = square(2.0, 2.0, 6.0);
        hole.reverse();
        let loops = vec![square(0.0, 0.0, 10.0), hole, square(4.0, 4.0, 2.0)];
        let (v, t) = triangulate(&loops).unwrap();
        // 100 - 36 + 4
        assert!((tri_area(&v, &t) - 68.0).abs() < 1e-9);
        assert!(point_in_region([5.0, 5.0], &loops));
        assert!(!point_in_region([3.0, 3.0], &loops));
        assert!(point_in_region([1.0, 1.0], &loops));
    }

    #[test]
    fn two_separate_loops_and_the_closing_point() {
        let mut a = square(0.0, 0.0, 1.0);
        a.push(a[0]);
        let b = square(5.0, 5.0, 2.0);
        let (v, t) = triangulate(&[a, b]).unwrap();
        assert!((tri_area(&v, &t) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn nothing_to_fill() {
        assert!(triangulate(&[]).is_none());
        assert!(triangulate(&[vec![[0.0, 0.0], [1.0, 1.0]]]).is_none());
    }
}
