// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage С30: the paper layouts of a drawing. A layout is drawn as AutoCAD draws it: the entities of its paper space
//! (frame, title block, notes) and, through each of its viewports, the model space at the scale of the viewport,
//! cut at the frame of the viewport; layers frozen in a viewport are not drawn in it. The viewport that stands for
//! the whole sheet (id 1) and viewports that are off draw nothing.
//!
//! A layout is read-only: the scene keeps the handles of the model entities, so a pick on the sheet leads to the
//! entity in the model; `paper_handles` names the entities of the sheet itself.

use acadrust::entities::{EntityType, Viewport};
use acadrust::objects::ObjectType;
use acadrust::CadDocument;
use serde_json::{json, Value};

use crate::scene::{Meta, Prim, Scene};
use crate::scene_emit::{prim_meta, Frozen, build_scene, build_scene_of, prim_meta_mut, each_point};

/// Segments of a circle drawn as a polyline when the frame of a viewport cuts it.
const CIRCLE_SEGMENTS: usize = 96;

/// The layouts of the drawing (not the model), in the order of their tabs.
fn layouts(doc: &CadDocument) -> Vec<&acadrust::objects::Layout> {
    let mut out: Vec<&acadrust::objects::Layout> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model") => Some(l),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.tab_order.cmp(&b.tab_order).then(a.name.cmp(&b.name)));
    out
}

fn block_name_of(doc: &CadDocument, l: &acadrust::objects::Layout) -> Option<String> {
    doc.block_records.iter().find(|br| br.handle == l.block_record).map(|br| br.name.clone())
}

/// The viewports of a layout that look into the model (not the one of the whole sheet, not those that are off).
pub(crate) fn viewports<'a>(doc: &'a CadDocument, block: &str) -> Vec<&'a Viewport> {
    doc.entities_in_block(block)
        .filter_map(|e| match e {
            EntityType::Viewport(v) if looks(v) => Some(&**v),
            _ => None,
        })
        .collect()
}

pub(crate) fn looks(v: &Viewport) -> bool {
    v.id != 1 && v.status.is_on && v.width > 0.0 && v.height > 0.0 && v.view_height > 0.0
}

/// The layouts and the blocks that hold their objects, in the order of the tabs.
pub(crate) fn of_paper(doc: &CadDocument) -> Vec<(&acadrust::objects::Layout, String)> {
    layouts(doc).into_iter().filter_map(|l| Some((l, block_name_of(doc, l)?))).collect()
}

/// The names of the layouts and the blocks that hold their objects, in the order of the tabs.
pub(crate) fn sheets(doc: &CadDocument) -> Vec<(String, String)> {
    layouts(doc).into_iter().filter_map(|l| Some((l.name.clone(), block_name_of(doc, l)?))).collect()
}

/// Model units per unit of paper (50 for 1:50 when both are millimetres).
pub(crate) fn scale_of(v: &Viewport) -> f64 {
    v.view_height / v.height
}

pub(crate) fn frozen_names(doc: &CadDocument, v: &Viewport) -> Vec<String> {
    v.frozen_layers.iter().filter_map(|h| doc.layers.iter().find(|l| l.handle == *h).map(|l| l.name.clone())).collect()
}

/// `layouts`: `{layouts: [{name, tab, paper: [w, h], viewports: [{h, center, size, scale, frozen}]}]}`.
pub fn layouts_json(doc: &CadDocument) -> Value {
    let list: Vec<Value> = layouts(doc)
        .into_iter()
        .map(|l| {
            let vps: Vec<Value> = block_name_of(doc, l)
                .map(|b| viewports(doc, &b))
                .unwrap_or_default()
                .into_iter()
                .map(|v| {
                    json!({
                        "h": format!("{:X}", v.common.handle.value()),
                        "center": [v.center.x, v.center.y],
                        "size": [v.width, v.height],
                        "scale": scale_of(v),
                        "frozen": frozen_names(doc, v),
                    })
                })
                .collect();
            json!({
                "name": l.name,
                "tab": l.tab_order,
                "paper": [l.max_limits.0 - l.min_limits.0, l.max_limits.1 - l.min_limits.1],
                "viewports": vps,
            })
        })
        .collect();
    json!({"layouts": list})
}

/// From the model into the paper of one viewport: `paper = center + R(twist) · (model − target − view centre) · k`.
struct Xf {
    from: [f64; 2],
    to: [f64; 2],
    k: f64,
    c: f64,
    s: f64,
    deg: f64,
    clip: [f64; 4],
}

impl Xf {
    fn of(v: &Viewport) -> Xf {
        let k = 1.0 / scale_of(v);
        let (s, c) = v.twist_angle.sin_cos();
        let (hw, hh) = (v.width / 2.0, v.height / 2.0);
        Xf {
            from: [v.view_target.x + v.view_center.x, v.view_target.y + v.view_center.y],
            to: [v.center.x, v.center.y],
            k,
            c,
            s,
            deg: v.twist_angle.to_degrees(),
            clip: [v.center.x - hw, v.center.y - hh, v.center.x + hw, v.center.y + hh],
        }
    }

    fn pt(&self, x: f64, y: f64) -> [f64; 2] {
        let (dx, dy) = ((x - self.from[0]) * self.k, (y - self.from[1]) * self.k);
        [self.to[0] + self.c * dx - self.s * dy, self.to[1] + self.s * dx + self.c * dy]
    }

    fn inside(&self, p: [f64; 2]) -> bool {
        p[0] >= self.clip[0] - 1e-9 && p[0] <= self.clip[2] + 1e-9 && p[1] >= self.clip[1] - 1e-9 && p[1] <= self.clip[3] + 1e-9
    }

    /// The part of the segment a-b inside the frame (Liang–Barsky).
    fn cut(&self, a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [(-dx, a[0] - self.clip[0]), (dx, self.clip[2] - a[0]), (-dy, a[1] - self.clip[1]), (dy, self.clip[3] - a[1])] {
            if p.abs() < 1e-15 {
                if q < 0.0 {
                    return None;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        (t0 <= t1).then(|| ([a[0] + dx * t0, a[1] + dy * t0], [a[0] + dx * t1, a[1] + dy * t1]))
    }

    /// A polygon cut at the frame (Sutherland–Hodgman).
    fn cut_polygon(&self, pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut out = pts.to_vec();
        for edge in 0..4 {
            let inside = |p: &[f64; 2]| match edge {
                0 => p[0] >= self.clip[0],
                1 => p[0] <= self.clip[2],
                2 => p[1] >= self.clip[1],
                _ => p[1] <= self.clip[3],
            };
            let meet = |a: [f64; 2], b: [f64; 2]| {
                let t = match edge {
                    0 => (self.clip[0] - a[0]) / (b[0] - a[0]),
                    1 => (self.clip[2] - a[0]) / (b[0] - a[0]),
                    2 => (self.clip[1] - a[1]) / (b[1] - a[1]),
                    _ => (self.clip[3] - a[1]) / (b[1] - a[1]),
                };
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            let input = std::mem::take(&mut out);
            for i in 0..input.len() {
                let (a, b) = (input[i], input[(i + 1) % input.len()]);
                match (inside(&a), inside(&b)) {
                    (true, true) => out.push(b),
                    (true, false) => out.push(meet(a, b)),
                    (false, true) => {
                        out.push(meet(a, b));
                        out.push(b);
                    }
                    (false, false) => {}
                }
            }
            if out.is_empty() {
                break;
            }
        }
        out
    }
}

fn flat(pts: &[[f64; 2]]) -> Vec<f64> {
    pts.iter().flat_map(|p| [p[0], p[1], 0.0]).collect()
}

fn pairs(flat3: &[f64]) -> Vec<[f64; 2]> {
    flat3.chunks_exact(3).map(|c| [c[0], c[1]]).collect()
}

/// A run of points on paper, cut at the frame: the pieces inside, as polylines (or the whole, closed, when it is all
/// inside).
fn cut_run(xf: &Xf, pts: &[[f64; 2]], closed: bool, meta: &Meta, out: &mut Vec<Prim>) {
    if pts.len() < 2 {
        return;
    }
    if pts.iter().all(|p| xf.inside(*p)) {
        out.push(Prim::Poly { p: flat(pts), closed, meta: meta.clone() });
        return;
    }
    let n = if closed { pts.len() } else { pts.len() - 1 };
    let mut run: Vec<[f64; 2]> = Vec::new();
    let flush = |run: &mut Vec<[f64; 2]>, out: &mut Vec<Prim>| {
        if run.len() >= 2 {
            out.push(Prim::Poly { p: flat(run), closed: false, meta: meta.clone() });
        }
        run.clear();
    };
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        match xf.cut(a, b) {
            Some((p, q)) => {
                let joins = run.last().is_some_and(|l| (l[0] - p[0]).abs() < 1e-9 && (l[1] - p[1]).abs() < 1e-9);
                if !joins {
                    flush(&mut run, out);
                    run.push(p);
                }
                run.push(q);
                if (q[0] - b[0]).abs() > 1e-9 || (q[1] - b[1]).abs() > 1e-9 {
                    flush(&mut run, out); // it leaves the frame here
                }
            }
            None => flush(&mut run, out),
        }
    }
    flush(&mut run, out);
}

fn arc_points(c: [f64; 3], r: f64, a0: f64, a1: f64) -> Vec<[f64; 2]> {
    let mut sweep = a1 - a0;
    while sweep <= 0.0 {
        sweep += 360.0;
    }
    let n = ((CIRCLE_SEGMENTS as f64 * sweep / 360.0).ceil() as usize).max(4);
    (0..=n)
        .map(|i| {
            let a = (a0 + sweep * i as f64 / n as f64).to_radians();
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// One primitive of the model through one viewport.
fn through(xf: &Xf, p: &Prim, out: &mut Vec<Prim>) {
    let mut meta = match p {
        Prim::Line { meta, .. } | Prim::Poly { meta, .. } | Prim::Circle { meta, .. } | Prim::Arc { meta, .. } | Prim::Text { meta, .. } | Prim::Point { meta, .. } | Prim::Face { meta, .. } | Prim::Mesh { meta, .. } | Prim::Image { meta, .. } | Prim::Fill { meta, .. } => meta.clone(),
    };
    // widths and dashes keep their look on paper
    meta.gw *= xf.k;
    for x in meta.lt.iter_mut() {
        *x *= xf.k;
    }
    match p {
        Prim::Line { p, .. } => {
            if let Some((a, b)) = xf.cut(xf.pt(p[0], p[1]), xf.pt(p[3], p[4])) {
                out.push(Prim::Line { p: [a[0], a[1], 0.0, b[0], b[1], 0.0], meta });
            }
        }
        Prim::Poly { p, closed, .. } => {
            let pts: Vec<[f64; 2]> = pairs(p).into_iter().map(|q| xf.pt(q[0], q[1])).collect();
            cut_run(xf, &pts, *closed, &meta, out);
        }
        Prim::Circle { c, r, .. } | Prim::Arc { c, r, .. } => {
            let (a0, a1) = match p {
                Prim::Arc { a0, a1, .. } => (*a0, *a1),
                _ => (0.0, 360.0),
            };
            let cc = xf.pt(c[0], c[1]);
            let rr = r * xf.k;
            let whole = xf.inside([cc[0] - rr, cc[1] - rr]) && xf.inside([cc[0] + rr, cc[1] + rr]);
            match p {
                Prim::Circle { .. } if whole => out.push(Prim::Circle { c: [cc[0], cc[1], 0.0], r: rr, meta }),
                Prim::Arc { .. } if whole => out.push(Prim::Arc { c: [cc[0], cc[1], 0.0], r: rr, a0: a0 + xf.deg, a1: a1 + xf.deg, meta }),
                _ => {
                    let pts: Vec<[f64; 2]> = arc_points(*c, *r, a0, a1).into_iter().map(|q| xf.pt(q[0], q[1])).collect();
                    cut_run(xf, &pts, false, &meta, out);
                }
            }
        }
        Prim::Text { p, s, h, rot, w, .. } => {
            let q = xf.pt(p[0], p[1]);
            if xf.inside(q) {
                out.push(Prim::Text { p: [q[0], q[1], 0.0], s: s.clone(), h: h * xf.k, rot: rot + xf.deg, w: w.map(|w| w * xf.k), meta });
            }
        }
        Prim::Point { p, .. } => {
            let q = xf.pt(p[0], p[1]);
            if xf.inside(q) {
                out.push(Prim::Point { p: [q[0], q[1], 0.0], meta });
            }
        }
        Prim::Face { p, fill, .. } => {
            let pts: Vec<[f64; 2]> = pairs(p).into_iter().map(|q| xf.pt(q[0], q[1])).collect();
            if *fill {
                let cut = xf.cut_polygon(&pts);
                if cut.len() >= 3 {
                    out.push(Prim::Fill { loops: vec![flat(&cut)], meta });
                }
            } else {
                cut_run(xf, &pts, true, &meta, out);
            }
        }
        // paper is flat: the edges of the body come as lines
        Prim::Mesh { .. } => {}
        Prim::Image { at, edge, file, .. } => {
            let cut = xf.cut_polygon(&pairs(edge).into_iter().map(|q| xf.pt(q[0], q[1])).collect::<Vec<_>>());
            if cut.len() >= 3 {
                let at: Vec<[f64; 2]> = pairs(at).into_iter().map(|q| xf.pt(q[0], q[1])).collect();
                out.push(Prim::Image { at: flat(&at), edge: flat(&cut), file: file.clone(), meta });
            }
        }
        Prim::Fill { loops, .. } => {
            let cut: Vec<Vec<f64>> = loops
                .iter()
                .map(|l| xf.cut_polygon(&pairs(l).into_iter().map(|q| xf.pt(q[0], q[1])).collect::<Vec<_>>()))
                .filter(|l| l.len() >= 3)
                .map(|l| flat(&l))
                .collect();
            if !cut.is_empty() {
                out.push(Prim::Fill { loops: cut, meta });
            }
        }
    }
}

/// The scene of a layout and the handles of its own entities; `Err` names the layouts there are.
pub fn layout_scene(doc: &CadDocument, name: &str) -> Result<(Scene, Vec<String>), String> {
    let all = layouts(doc);
    let Some(l) = all.iter().find(|l| l.name == name).or_else(|| all.iter().find(|l| l.name.eq_ignore_ascii_case(name))) else {
        let names: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
        return Err(format!("the drawing has no layout {name} (it has: {})", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
    };
    let block = block_name_of(doc, l).ok_or_else(|| format!("the layout {name} has no block of its own"))?;
    // the sheet itself
    let own: Vec<&EntityType> = crate::scene_more::block_in_order(doc, &block).into_iter().filter(|e| !matches!(e, EntityType::Viewport(_))).collect();
    let paper_handles: Vec<String> = own.iter().map(|e| format!("{:X}", e.common().handle.value())).collect();
    let mut scene = build_scene_of(doc, own.into_iter(), 2_000_000);
    // the model through each viewport, under the sheet's own lines
    let vps = viewports(doc, &block);
    if !vps.is_empty() {
        let model = build_scene(doc);
        let mut through_all = Vec::new();
        for v in &vps {
            let xf = Xf::of(v);
            let mut frozen = Frozen::new(frozen_names(doc, v));
            for p in model.prims.iter() {
                if frozen.hides(doc, prim_meta(p)).is_some() {
                    continue;
                }
                through(&xf, p, &mut through_all);
            }
            // the frame of the viewport, on its own layer (a layer that does not print is usually off)
            let mut frame = Prim::Poly { p: flat(&[[xf.clip[0], xf.clip[1]], [xf.clip[2], xf.clip[1]], [xf.clip[2], xf.clip[3]], [xf.clip[0], xf.clip[3]]]), closed: true, meta: Meta::default() };
            {
                let m = prim_meta_mut(&mut frame);
                m.h = format!("{:X}", v.common.handle.value());
                m.l = v.common.layer.clone();
                m.ty = "VIEWPORT".into();
                m.col = scene.layers.iter().find(|x| x.name == v.common.layer).map_or(0x808080, |x| x.color);
                m.lw = crate::scene::DEFAULT_LINE_WEIGHT;
            }
            through_all.push(frame);
        }
        let mut prims = through_all;
        prims.append(&mut scene.prims);
        scene.prims = prims;
        *scene.counts.entry("VIEWPORT".into()).or_insert(0) += vps.len();
    }
    // the box of the sheet
    let mut b = [f64::INFINITY, f64::INFINITY, 0.0, f64::NEG_INFINITY, f64::NEG_INFINITY, 0.0];
    for p in &scene.prims {
        each_point(p, |q| {
            b[0] = b[0].min(q[0]);
            b[1] = b[1].min(q[1]);
            b[3] = b[3].max(q[0]);
            b[4] = b[4].max(q[1]);
        });
    }
    scene.bounds = if b[0].is_finite() { b } else { [0.0; 6] };
    let (lo, hi) = (l.min_limits, l.max_limits);
    scene.declared_bounds = (hi.0 > lo.0 && hi.1 > lo.1).then_some([lo.0, lo.1, 0.0, hi.0, hi.1, 0.0]);
    scene.view_bounds = None;
    Ok((scene, paper_handles))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xf() -> Xf {
        Xf { from: [0.0, 0.0], to: [0.0, 0.0], k: 1.0, c: 1.0, s: 0.0, deg: 0.0, clip: [0.0, 0.0, 10.0, 10.0] }
    }

    #[test]
    fn a_segment_is_cut_at_the_frame() {
        let x = xf();
        let (a, b) = x.cut([-5.0, 5.0], [5.0, 5.0]).unwrap();
        assert_eq!((a, b), ([0.0, 5.0], [5.0, 5.0]));
        assert!(x.cut([-5.0, -5.0], [-1.0, 20.0]).is_none());
    }

    #[test]
    fn a_polyline_leaving_and_coming_back_gives_two_pieces() {
        let x = xf();
        let mut out = Vec::new();
        cut_run(&x, &[[2.0, 2.0], [2.0, 15.0], [8.0, 15.0], [8.0, 2.0]], false, &Meta::default(), &mut out);
        assert_eq!(out.len(), 2, "{out:?}");
    }

    #[test]
    fn a_square_cut_by_a_corner_of_the_frame_is_a_smaller_square() {
        let x = xf();
        let cut = x.cut_polygon(&[[5.0, 5.0], [15.0, 5.0], [15.0, 15.0], [5.0, 15.0]]);
        assert_eq!(cut.len(), 4);
        assert!(cut.iter().all(|p| p[0] >= 5.0 && p[0] <= 10.0 && p[1] >= 5.0 && p[1] <= 10.0));
    }
}
