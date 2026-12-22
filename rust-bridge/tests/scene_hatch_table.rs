// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// ТЗ 2, С2 (T18): hatches are filled regions and pattern lines, a table is a grid with the text of its cells, and the
// picture `view` draws text with the embedded vector font. The drawings are made here with acadrust, no file is kept.
use std::ffi::{CStr, CString};

use acadrust::document::CadDocument;
use acadrust::entities::{
    BoundaryEdge, BoundaryPath, EntityType, Hatch, HatchPattern, HatchPatternLine, Line, PolylineEdge, Table, Text,
};
use acadrust::io::dxf::DxfWriter;
use acadrust::types::{Vector2, Vector3};

use cadbridge::fill;
use cadbridge::raster::png::decode_png_rgb;
use cadbridge::render_scene::RenderScene;
use cadbridge::scene::{Prim, Scene};
use cadbridge::scene_emit::build_scene;
use cadbridge::view::unpack;
use cadbridge::{cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BoundaryPath {
    let mut path = BoundaryPath::external();
    let pts = vec![Vector2::new(x0, y0), Vector2::new(x1, y0), Vector2::new(x1, y1), Vector2::new(x0, y1)];
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(pts, true)));
    path
}

fn ansi31(spacing_scale: f64) -> HatchPattern {
    // the pattern line as a file keeps it: 45 degrees, the offset already along the perpendicular (3.2 apart)
    let d = 2.2627417 * spacing_scale;
    let mut p = HatchPattern::new("ANSI31");
    p.add_line(HatchPatternLine {
        angle: std::f64::consts::FRAC_PI_4,
        base_point: Vector2::new(0.0, 0.0),
        offset: Vector2::new(-d, d),
        dash_lengths: vec![],
    });
    p
}

fn scene_with(e: EntityType) -> Scene {
    let mut doc = CadDocument::new();
    doc.add_entity(e).expect("add entity");
    build_scene(&doc)
}

fn region_of(prim: &Prim) -> Vec<fill::Loop> {
    match prim {
        Prim::Fill { loops, .. } => loops.iter().map(|l| l.chunks_exact(3).map(|c| [c[0], c[1]]).collect()).collect(),
        other => panic!("not a fill: {other:?}"),
    }
}

fn triangle_area(verts: &[[f64; 2]], tris: &[u32]) -> f64 {
    tris.chunks_exact(3)
        .map(|t| {
            let (a, b, c) = (verts[t[0] as usize], verts[t[1] as usize], verts[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
        })
        .sum()
}

#[test]
fn hatch_solid_area() {
    let mut h = Hatch::solid();
    h.add_path(rect(0.0, 0.0, 100.0, 100.0));
    h.add_path(rect(40.0, 40.0, 60.0, 60.0));
    let sc = scene_with(EntityType::Hatch(Box::new(h)));
    let fills: Vec<&Prim> = sc.prims.iter().filter(|p| matches!(p, Prim::Fill { .. })).collect();
    assert_eq!(fills.len(), 1, "{:?}", sc.prims.len());
    assert_eq!(sc.prims.len(), 1, "a solid hatch is one fill and nothing else");
    let loops = region_of(fills[0]);
    assert_eq!(loops.len(), 2);
    let (v, t) = fill::triangulate(&loops).expect("triangles");
    // the square 100 x 100 without the hole 20 x 20
    assert!((triangle_area(&v, &t) - 9600.0).abs() < 1e-6, "{}", triangle_area(&v, &t));
    assert!((fill::region_area(&loops) - 9600.0).abs() < 1e-6);
    // no triangle lies in the hole
    for tri in t.chunks_exact(3) {
        let c = [
            (v[tri[0] as usize][0] + v[tri[1] as usize][0] + v[tri[2] as usize][0]) / 3.0,
            (v[tri[0] as usize][1] + v[tri[1] as usize][1] + v[tri[2] as usize][1]) / 3.0,
        ];
        assert!(!(c[0] > 40.0 && c[0] < 60.0 && c[1] > 40.0 && c[1] < 60.0), "{c:?} is in the hole");
    }
    let json = fills[0].to_json();
    assert_eq!(json["k"], "FILL");
    assert_eq!(json["ty"], "HATCH");
    assert_eq!(json["loops"].as_array().unwrap().len(), 2);
}

#[test]
fn hatch_ansi31_inside() {
    let mut h = Hatch::with_pattern(ansi31(1.0));
    h.add_path(rect(0.0, 0.0, 100.0, 100.0));
    let sc = scene_with(EntityType::Hatch(Box::new(h)));
    let lines: Vec<[f64; 6]> = sc.prims.iter().filter_map(|p| if let Prim::Line { p, .. } = p { Some(*p) } else { None }).collect();
    // 100 * sqrt(2) across, 3.2 apart: about 44 lines
    assert!((40..=48).contains(&lines.len()), "{} lines", lines.len());
    let eps = 1e-6;
    for l in &lines {
        for (x, y) in [(l[0], l[1]), (l[3], l[4])] {
            assert!(x >= -eps && x <= 100.0 + eps && y >= -eps && y <= 100.0 + eps, "({x}, {y}) is outside");
        }
        // 45 degrees
        assert!(((l[3] - l[0]).abs() - (l[4] - l[1]).abs()).abs() < 1e-6, "{l:?}");
    }
    assert!(sc.prims.iter().all(|p| !matches!(p, Prim::Fill { .. })), "a pattern is lines, not a fill");
    // the pattern as a file keeps it is not scaled once more: scale 2 in the object changes nothing here
    let mut h2 = Hatch::with_pattern(ansi31(1.0));
    h2.pattern_scale = 2.0;
    h2.add_path(rect(0.0, 0.0, 100.0, 100.0));
    let n2 = scene_with(EntityType::Hatch(Box::new(h2))).prims.len();
    assert_eq!(n2, lines.len());
}

#[test]
fn a_pattern_too_dense_keeps_the_outline_and_a_light_fill_and_warns() {
    let mut h = Hatch::with_pattern(ansi31(0.0005));
    h.add_path(rect(0.0, 0.0, 100.0, 100.0));
    let sc = scene_with(EntityType::Hatch(Box::new(h)));
    assert_eq!(sc.prims.iter().filter(|p| matches!(p, Prim::Fill { .. })).count(), 1);
    assert_eq!(sc.prims.iter().filter(|p| matches!(p, Prim::Poly { closed: true, .. })).count(), 1);
    assert!(sc.prims.len() < 10, "{} prims", sc.prims.len());
    assert!(sc.warnings.iter().any(|w| w["type"] == "hatch_pattern_too_dense"), "{:?}", sc.warnings);
}

fn table_2x2() -> Table {
    let mut t = Table::new(Vector3::new(1000.0, 2000.0, 0.0), 2, 2);
    for c in &mut t.columns {
        c.width = 40.0;
    }
    for r in &mut t.rows {
        r.height = 10.0;
    }
    for (r, c, s) in [(0, 0, "Спальня"), (0, 1, "Кухня"), (1, 0, "12,5 м²"), (1, 1, "ООО «Рога»")] {
        t.rows[r].cells[c].set_text(s);
    }
    t
}

#[test]
fn table_grid_and_text() {
    let sc = scene_with(EntityType::Table(Box::new(table_2x2())));
    let lines: Vec<[f64; 6]> = sc.prims.iter().filter_map(|p| if let Prim::Line { p, .. } = p { Some(*p) } else { None }).collect();
    let texts: Vec<(&String, [f64; 3], f64)> =
        sc.prims.iter().filter_map(|p| if let Prim::Text { s, p, h, .. } = p { Some((s, *p, *h)) } else { None }).collect();
    assert_eq!(lines.len(), 6, "3 horizontal + 3 vertical");
    assert_eq!(lines.iter().filter(|l| (l[1] - l[4]).abs() < 1e-9).count(), 3);
    assert_eq!(texts.len(), 4);
    for want in ["Спальня", "Кухня", "12,5 м²", "ООО «Рога»"] {
        assert!(texts.iter().any(|t| t.0 == want), "no text {want:?} in {texts:?}");
    }
    // the table hangs down from its insertion point: x 1000..1080, y 1980..2000
    for (s, p, h) in &texts {
        assert!(p[0] >= 1000.0 && p[0] <= 1080.0 && p[1] >= 1980.0 && p[1] <= 2000.0 && *h > 0.0, "{s} at {p:?}");
    }
    let xmax = lines.iter().map(|l| l[0].max(l[3])).fold(f64::MIN, f64::max);
    let ymin = lines.iter().map(|l| l[1].min(l[4])).fold(f64::MAX, f64::min);
    assert!((xmax - 1080.0).abs() < 1e-9 && (ymin - 1980.0).abs() < 1e-9);
    // all of it answers to the one handle of the table
    let handles: std::collections::HashSet<String> = sc.prims.iter().map(|p| p.to_json()["h"].as_str().unwrap().to_string()).collect();
    assert_eq!(handles.len(), 1, "{handles:?}");
}

#[test]
fn a_table_with_an_anonymous_block_is_drawn_from_the_block() {
    let mut doc = CadDocument::new();
    let br = doc.allocate_handle();
    let mut rec = acadrust::tables::BlockRecord::new("*T1");
    rec.handle = br;
    doc.block_records.add(rec).expect("block");
    let mut l = EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 7.0, 0.0, 0.0));
    l.common_mut().handle = doc.allocate_handle();
    l.common_mut().owner_handle = br;
    doc.add_entity(l).expect("line in block");
    let mut t = table_2x2();
    t.block_name = "*T1".into();
    doc.add_entity(EntityType::Table(Box::new(t))).expect("table");
    let sc = build_scene(&doc);
    // the line of the block and nothing of the grid built from the numbers; the block begins at the insertion point
    assert_eq!(sc.prims.len(), 1, "{:?}", sc.prims);
    let Prim::Line { p, .. } = &sc.prims[0] else { panic!("{:?}", sc.prims) };
    assert_eq!(*p, [1000.0, 2000.0, 0.0, 1007.0, 2000.0, 0.0]);
    assert_eq!(sc.prims[0].to_json()["ty"], "TABLE");
}

fn glyph_box(sc: &Scene, s: &str) -> (f64, f64, usize) {
    let rs = RenderScene::from_cad(sc);
    let i = rs.infos.iter().position(|i| i.class == "TEXT").unwrap_or_else(|| panic!("no TEXT draw for {s:?}"));
    let d = &rs.draws[i];
    (d.bbox.hi[0] - d.bbox.lo[0], d.bbox.hi[1] - d.bbox.lo[1], d.triangle_count())
}

#[test]
fn text_has_letters_in_the_picture_scene() {
    let mut t = Text::with_value("Спальня 12,5 м²", Vector3::new(10.0, 10.0, 0.0));
    t.height = 10.0;
    let sc = scene_with(EntityType::Text(t));
    let (w, h, tris) = glyph_box(&sc, "Спальня 12,5 м²");
    let want = cadbridge::font::text_width("Спальня 12,5 м²", 10.0);
    // the box of the letters is a little narrower than the advance, never wider
    assert!(w <= want + 1e-3 && w > want * 0.9, "{w} against {want}");
    // capitals 10 high, the tail of the comma and of "я" below the line, "²" above the x-height
    assert!((10.0..16.0).contains(&h), "{h}");
    assert!(tris > 100, "{tris} triangles");
}

#[test]
fn a_text_with_a_sign_the_font_lacks_still_draws_and_does_not_panic() {
    let mut t = Text::with_value("ก A", Vector3::new(0.0, 0.0, 0.0));
    t.height = 5.0;
    let sc = scene_with(EntityType::Text(t));
    let (_, _, tris) = glyph_box(&sc, "ก A");
    assert!(tris > 0);
}

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

/// Dark pixels of the picture `view` makes of this drawing.
fn ink_of(doc: &CadDocument, name: &str) -> usize {
    let dir = std::env::temp_dir().join(format!("sikkatu-t18-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("d.dxf");
    DxfWriter::new(doc).write_to_file(&path).expect("write dxf");
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().expect("open");
    // the same camera for both drawings: the box of the two lines
    let req = serde_json::json!({
        "op": "view", "width": 800, "height": 300,
        "camera": {"eye": [100.0, 30.0, 400.0], "target": [100.0, 30.0, 0.0], "up": [0.0, 1.0, 0.0], "ortho_height": 90.0}
    });
    let buf = cb_call_bytes(id, CString::new(req.to_string()).unwrap().as_ptr());
    let bytes = unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec();
    cb_free_bytes(buf);
    cb_close(id);
    let parts = unpack(&bytes).expect("bundle");
    let head: serde_json::Value = serde_json::from_slice(parts[0]).unwrap();
    let names: Vec<&str> = head["parts"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let png = names.iter().position(|x| *x == "png").expect("png part");
    let (w, h, rgb) = decode_png_rgb(parts[png]).expect("png");
    let bg = [rgb[0] as i32, rgb[1] as i32, rgb[2] as i32];
    let mut ink = 0usize;
    for y in 0..h {
        for x in 0..w {
            let p = &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
            if (p[0] as i32 - bg[0]).abs() + (p[1] as i32 - bg[1]).abs() + (p[2] as i32 - bg[2]).abs() > 120 {
                ink += 1;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    ink
}

#[test]
fn view_shows_the_text_as_letters() {
    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 200.0, 0.0, 0.0))).unwrap();
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 60.0, 0.0, 200.0, 60.0, 0.0))).unwrap();
    let without = ink_of(&doc, "plain");
    let mut t = Text::with_value("Спальня 12,5 м²", Vector3::new(10.0, 20.0, 0.0));
    t.height = 12.0;
    doc.add_entity(EntityType::Text(t)).unwrap();
    let with = ink_of(&doc, "text");
    assert!(without > 100, "the two lines are visible: {without}");
    // fifteen letters 12 units high on a picture 90 units high at 300 pixels are well over a thousand dark pixels
    assert!(with > without + 1_000, "{without} pixels without the text, {with} with it");
}
