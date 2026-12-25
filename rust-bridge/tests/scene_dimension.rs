// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// DIMENSION handling (review item 9 tail + item 11): the ready anonymous
// block (Dimension.base().block_name) is emitted FIRST — not exploded when
// non-empty — and every nested primitive carries the dimension's handle so
// tapping any fragment selects the whole dimension.
use acadrust::document::CadDocument;
use acadrust::entities::{
    Dimension, DimensionAligned, DimensionBase, DimensionLinear, DimensionRadius, DimensionType, EntityType, Line,
};
use acadrust::tables::DimStyle;
use acadrust::types::{Handle, Vector3};

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

fn build_block(doc: &mut CadDocument, name: &str, ents: Vec<EntityType>) {
    let br_handle = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new(name);
    br.handle = br_handle;
    let mut ents_h = ents;
    for e in &mut ents_h {
        let h = doc.allocate_handle();
        e.common_mut().handle = h;
        e.common_mut().owner_handle = br_handle;
    }
    doc.block_records.add(br).expect("add block");
    for e in ents_h {
        doc.add_entity(e).expect("add block entity");
    }
}

fn dimension_with_block(block_name: &str, handle: u64) -> EntityType {
    let mut base = DimensionBase::new(DimensionType::Linear);
    base.block_name = block_name.to_string();
    let mut dl = DimensionLinear {
        base,
        first_point: Vector3::new(0.0, 0.0, 0.0),
        second_point: Vector3::new(10.0, 0.0, 0.0),
        definition_point: Vector3::new(0.0, 5.0, 0.0),
        rotation: 0.0,
        ext_line_rotation: 0.0,
    };
    dl.base.common.handle = Handle::new(handle);
    EntityType::Dimension(Box::new(Dimension::Linear(dl)))
}

#[test]
fn dim_anonymous_block_is_used_first() {
    let mut doc = CadDocument::new();
    // Anonymous *D12 with exactly 2 unique-content lines: block-first order
    // means the scene must show exactly these 2 prims (exploding the
    // dimension would have produced its own arrows/text/dim-line instead).
    build_block(
        &mut doc,
        "*D12",
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 0.0, 10.0, 0.0)),
            EntityType::Line(Line::from_coords(1.0, 0.0, 0.0, 1.0, 10.0, 0.0)),
        ],
    );
    doc.add_entity(dimension_with_block("*D12", 0xD)).expect("add dim");

    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 2, "block-first: exactly the 2 block lines");
    for p in &scene.prims {
        let meta = match p {
            Prim::Line { meta, .. } => meta.clone(),
                                                                            

            _ => panic!("expected LINE from the anonymous block, got {p:?}"),
        };
        assert_eq!(
            meta.h, "D",
            "every DIMENSION descendant shares the dimension handle"
        );
    }
}

#[test]
fn dim_handle_shared_even_without_anonymous_block() {
    let mut doc = CadDocument::new();
    // No block named *D0 -> fallback to EntityType::explode() must still
    // stamp every produced primitive with the dimension's handle.
    doc.add_entity(dimension_with_block("*missing", 0xE)).expect("add dim");
    let scene = build_scene(&doc);
    // Not asserting exact prim count here (autoCAD answers vary); just that
    // every primitive, whatever it is, carries handle E.
    for p in &scene.prims {
        let meta = match p {
            Prim::Line { meta, .. } | Prim::Poly { meta, .. } => meta,
            Prim::Circle { meta, .. } | Prim::Arc { meta, .. } => meta,
            Prim::Text { meta, .. } | Prim::Point { meta, .. } | Prim::Face { meta, .. } | Prim::Fill { meta, .. } => meta,
            Prim::Mesh { meta, .. } | Prim::Image { meta, .. } => meta,
        };
        assert_eq!(
            meta.h, "E",
            "explode() fallback must still stamp the dimension handle"
        );
    }
}

#[test]
fn defpoints_in_dimension_block_are_skipped() {
    // A5: a POINT on layer Defpoints inside an anonymous *D block is a
    // definition point — it must not reach the scene; the LINE stays.
    let mut doc = CadDocument::new();
    let mut pt = acadrust::entities::Point::new();
    pt.common.layer = "Defpoints".to_string();
    build_block(
        &mut doc,
        "*D20",
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 0.0, 10.0, 0.0)),
            EntityType::Point(pt),
        ],
    );
    doc.add_entity(dimension_with_block("*D20", 0xF)).expect("add dim");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1, "Defpoints POINT must be skipped");
    assert!(matches!(scene.prims[0], Prim::Line { .. }), "remaining prim is the LINE");
}

// ---- C2.3: a dimension without a block is built here, in the style of the drawing

fn texts(doc: &CadDocument) -> Vec<(String, f64, [f64; 3])> {
    build_scene(doc)
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Text { s, h, p, .. } => Some((s.clone(), *h, *p)),
            _ => None,
        })
        .collect()
}

fn aligned(a: (f64, f64), b: (f64, f64), offset: f64, style: &str) -> EntityType {
    let mut d = DimensionAligned::new(Vector3::new(a.0, a.1, 0.0), Vector3::new(b.0, b.1, 0.0));
    d.set_offset(offset);
    d.base.style_name = style.to_string();
    d.base.common.handle = Handle::new(0x30);
    EntityType::Dimension(Box::new(Dimension::Aligned(d)))
}

fn doc_with_style(name: &str, edit: impl FnOnce(&mut DimStyle)) -> CadDocument {
    let mut doc = CadDocument::new();
    let mut st = DimStyle::new(name);
    edit(&mut st);
    doc.dim_styles.add(st).expect("add style");
    doc
}

#[test]
fn dim_text_style() {
    // DIMDEC 0: "3000", not "3000.0000"
    let mut doc = doc_with_style("S0", |s| {
        s.dimdec = 0;
        s.dimzin = 0;
    });
    doc.add_entity(aligned((0.0, 0.0), (3000.0, 0.0), 500.0, "S0")).unwrap();
    let t = texts(&doc);
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!(t[0].0, "3000");
    // DIMDEC 2 keeps its zeros, DIMZIN 8 takes them away
    let mut doc = doc_with_style("S2", |s| {
        s.dimdec = 2;
        s.dimzin = 0;
    });
    doc.add_entity(aligned((0.0, 0.0), (3000.0, 0.0), 500.0, "S2")).unwrap();
    assert_eq!(texts(&doc)[0].0, "3000.00");
    let mut doc = doc_with_style("S8", |s| {
        s.dimdec = 2;
        s.dimzin = 8;
    });
    doc.add_entity(aligned((0.0, 0.0), (3000.0, 0.0), 500.0, "S8")).unwrap();
    assert_eq!(texts(&doc)[0].0, "3000");
    // the factor, the rounding and the suffix
    let mut doc = doc_with_style("SM", |s| {
        s.dimdec = 1;
        s.dimzin = 8;
        s.dimlfac = 0.001;
        s.dimrnd = 0.05;
        s.dimpost = "<> m".to_string();
    });
    doc.add_entity(aligned((0.0, 0.0), (3123.0, 0.0), 500.0, "SM")).unwrap();
    assert_eq!(texts(&doc)[0].0, "3.1 m");
    // a text typed by the person, with the measurement where <> stands
    let mut e = aligned((0.0, 0.0), (3000.0, 0.0), 500.0, "S8");
    if let EntityType::Dimension(d) = &mut e {
        d.base_mut().set_text_override(Some("<> typ".to_string()));
    }
    let mut doc = doc_with_style("S8", |s| s.dimdec = 0);
    doc.add_entity(e).unwrap();
    assert_eq!(texts(&doc)[0].0, "3000 typ");
}

#[test]
fn dim_is_drawn_with_offset_arrows_and_text() {
    let mut doc = doc_with_style("G", |s| {
        s.dimexo = 0.1;
        s.dimexe = 0.2;
        s.dimasz = 0.5;
        s.dimtxt = 0.5;
        s.dimgap = 0.1;
    });
    doc.add_entity(aligned((0.0, 0.0), (10.0, 0.0), 2.0, "G")).unwrap();
    let scene = build_scene(&doc);
    let lines: Vec<[f64; 6]> = scene
        .prims
        .iter()
        .filter_map(|p| if let Prim::Line { p, .. } = p { Some(*p) } else { None })
        .collect();
    assert_eq!(lines.len(), 3, "two extension lines and the dimension line: {lines:?}");
    // the dimension line is at the offset, from one extension line to the other
    assert!(lines.iter().any(|l| (l[1] - 2.0).abs() < 1e-9 && (l[4] - 2.0).abs() < 1e-9 && (l[0] - l[3]).abs() > 9.9), "{lines:?}");
    // the extension lines start a little off the measured point and end a little past the dimension line
    for x in [0.0, 10.0] {
        let l = lines.iter().find(|l| (l[0] - x).abs() < 1e-9 && (l[3] - x).abs() < 1e-9).expect("extension line");
        assert!((l[1] - 0.1).abs() < 1e-9 && (l[4] - 2.2).abs() < 1e-9, "{l:?}");
    }
    let arrows: Vec<&Vec<f64>> = scene
        .prims
        .iter()
        .filter_map(|p| if let Prim::Poly { p, closed: true, .. } = p { Some(p) } else { None })
        .collect();
    assert_eq!(arrows.len(), 2, "two arrows");
    for (arrow, tip_x) in arrows.iter().zip([0.0, 10.0]) {
        assert!((arrow[0] - tip_x).abs() < 1e-9 && (arrow[1] - 2.0).abs() < 1e-9, "the tip is on the measured point: {arrow:?}");
        // the base is DIMASZ towards the middle
        assert!((((arrow[3] + arrow[6]) / 2.0 - 5.0).abs() - ((arrow[0] - 5.0).abs() - 0.5)).abs() < 1e-9, "{arrow:?}");
    }
    let t = texts(&doc);
    // above the line, its middle on the middle of the line (stage C22: the row starts half its width to the left)
    assert_eq!(t[0].0, "10");
    let half = cadbridge::font::text_width("10", 0.5) / 2.0;
    assert!(t[0].2[1] > 2.0 && (t[0].2[0] + half - 5.0).abs() < 1e-9, "{t:?}");
    assert!((t[0].1 - 0.5).abs() < 1e-9);
}

#[test]
fn dim_tick_and_scale() {
    let mut doc = doc_with_style("T", |s| {
        s.dimtsz = 0.2;
        s.dimscale = 2.0;
        s.dimtxt = 1.0;
    });
    doc.add_entity(aligned((0.0, 0.0), (10.0, 0.0), 2.0, "T")).unwrap();
    let scene = build_scene(&doc);
    let n_lines = scene.prims.iter().filter(|p| matches!(p, Prim::Line { .. })).count();
    let n_poly = scene.prims.iter().filter(|p| matches!(p, Prim::Poly { .. })).count();
    assert_eq!((n_lines, n_poly), (5, 0), "extension lines, dimension line and two ticks, no triangles");
    let t = texts(&doc);
    assert!((t[0].1 - 2.0).abs() < 1e-9, "text height is DIMTXT times DIMSCALE: {t:?}");
}

#[test]
fn dim_horizontal_runs_along_x_and_keeps_the_handle() {
    let mut doc = CadDocument::new();
    let mut d = DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 5.0, 0.0));
    d.definition_point = Vector3::new(10.0, 8.0, 0.0);
    d.base.common.handle = Handle::new(0x31);
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d)))).unwrap();
    let scene = build_scene(&doc);
    let dim_line = scene
        .prims
        .iter()
        .find_map(|p| match p {
            Prim::Line { p, .. } if (p[1] - 8.0).abs() < 1e-9 && (p[4] - 8.0).abs() < 1e-9 => Some(*p),
            _ => None,
        })
        .expect("the dimension line at y = 8");
    assert!((dim_line[0] - 0.0).abs() < 1e-9 && (dim_line[3] - 10.0).abs() < 1e-9, "{dim_line:?}");
    for p in &scene.prims {
        let meta = match p {
            Prim::Line { meta, .. } | Prim::Poly { meta, .. } | Prim::Text { meta, .. } => meta,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(meta.h, "31");
        assert_eq!(meta.ty, "DIMENSION");
    }
    assert_eq!(texts(&doc)[0].0, "10");
}

#[test]
fn dim_radius_gets_the_text_of_the_style() {
    let mut doc = doc_with_style("R1", |s| {
        s.dimdec = 1;
        s.dimzin = 0;
    });
    let mut d = DimensionRadius::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(5.0, 0.0, 0.0));
    d.base.style_name = "R1".to_string();
    d.base.common.handle = Handle::new(0x32);
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Radius(d)))).unwrap();
    assert_eq!(texts(&doc)[0].0, "R5.0");
}

#[test]
fn a_dimension_made_here_reads_on_its_drawing() {
    // millimetres and metres alike: the text is about a thirtieth of the dimension
    for (len, want) in [(3000.0, 100.0), (5.0, 0.2), (12000.0, 400.0)] {
        let mut doc = CadDocument::new();
        let style = cadbridge::dim_build::sized_style(&mut doc, len);
        let st = doc.dim_styles.get(&style).expect("the style is in the drawing");
        assert!(st.dimtxt / want > 0.7 && st.dimtxt / want < 1.5, "{len}: {} vs {want}", st.dimtxt);
        // the same size again makes no second style
        assert_eq!(cadbridge::dim_build::sized_style(&mut doc, len), style);
    }
}
