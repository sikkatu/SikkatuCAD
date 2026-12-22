// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// С22 (ТЗ SikkatuCAD 5): the text of a drawing sits where the file puts it. A sheet of circles with one text in each:
// every MTEXT attachment point, every TEXT alignment (72 x 73), one turned by 90 degrees and one of two rows centred.
// The sheet goes through a DXF file (the group codes 71, 72, 73, 11 are what is read) and the scene of the core; the
// middle of the box of every row (its width from the core, its capitals) must be in the middle of its circle within
// 2 % of the height.
use acadrust::document::CadDocument;
use acadrust::entities::{
    AttachmentPoint, Circle, EntityType, MText, Table, TableCell, Text, TextHorizontalAlignment as H,
    TextVerticalAlignment as V,
};
use acadrust::io::dxf::{DxfReader, DxfWriter};
use acadrust::objects::ObjectType;
use acadrust::types::Vector3;

use cadbridge::font;
use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

const HT: f64 = 250.0;
const R: f64 = 600.0;

fn v3(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

/// Written as a DXF file and read back, as a sheet of Sikkatu comes to the app.
fn through_a_file(doc: &CadDocument) -> CadDocument {
    let bytes = DxfWriter::new(doc).write_to_vec().expect("write");
    DxfReader::from_reader(std::io::Cursor::new(bytes)).expect("reader").read().expect("read")
}

/// (row, left end of the baseline, height, angle, width) of every TEXT primitive.
fn rows(doc: &CadDocument) -> Vec<(String, [f64; 3], f64, f64, f64)> {
    build_scene(doc)
        .prims
        .into_iter()
        .filter_map(|p| match p {
            Prim::Text { s, p, h, rot, w, .. } => {
                let w = w.unwrap_or_else(|| font::text_width(&s, h));
                Some((s, p, h, rot, w))
            }
            _ => None,
        })
        .collect()
}

/// The middle of the box of a row: half its width along it, half a capital up from the baseline.
fn middle(p: [f64; 3], h: f64, rot: f64, w: f64) -> (f64, f64) {
    let (s, c) = rot.to_radians().sin_cos();
    let (u, v) = (w / 2.0, h / 2.0);
    (p[0] + u * c - v * s, p[1] + u * s + v * c)
}

/// The circles of a sheet and the label each one holds.
struct Sheet {
    doc: CadDocument,
    circles: Vec<(String, (f64, f64))>,
}

impl Sheet {
    fn new() -> Sheet {
        Sheet { doc: CadDocument::new(), circles: Vec::new() }
    }

    fn circle(&mut self, label: &str, c: (f64, f64)) {
        self.doc.add_entity(EntityType::Circle(Circle::from_center_radius(v3(c.0, c.1), R))).unwrap();
        self.circles.push((label.to_string(), c));
    }
}

#[test]
fn every_alignment_puts_the_row_in_the_middle_of_its_circle() {
    let mut sheet = Sheet::new();
    let d = font::descent();
    // MTEXT: nine attachment points, one row each; the point is placed so that the rule puts the row in the circle
    let aps = [
        AttachmentPoint::TopLeft,
        AttachmentPoint::TopCenter,
        AttachmentPoint::TopRight,
        AttachmentPoint::MiddleLeft,
        AttachmentPoint::MiddleCenter,
        AttachmentPoint::MiddleRight,
        AttachmentPoint::BottomLeft,
        AttachmentPoint::BottomCenter,
        AttachmentPoint::BottomRight,
    ];
    for (k, ap) in aps.iter().enumerate() {
        let label = format!("M{}", k + 1);
        let c = (2000.0 * k as f64, 0.0);
        let w = font::text_width(&label, HT);
        let (col, row) = (k % 3, k / 3);
        // from the middle of the box to the point the attachment names
        let dx = [-w / 2.0, 0.0, w / 2.0][col];
        let dy = [HT / 2.0, 0.0, -HT / 2.0][row];
        let mut m = MText::with_value(&label, v3(c.0 + dx, c.1 + dy));
        m.height = HT;
        m.rectangle_width = 0.0;
        m.attachment_point = *ap;
        sheet.doc.add_entity(EntityType::MText(Box::new(m))).unwrap();
        sheet.circle(&label, c);
    }
    // TEXT: every horizontal (left, centre, right, middle) with every vertical (baseline, bottom, middle, top)
    let hs = [(H::Left, "L"), (H::Center, "C"), (H::Right, "R"), (H::Middle, "M")];
    let vs = [(V::Baseline, "b"), (V::Bottom, "u"), (V::Middle, "m"), (V::Top, "t")];
    for (i, (ha, hn)) in hs.iter().enumerate() {
        for (j, (va, vn)) in vs.iter().enumerate() {
            if *ha == H::Middle && *va != V::Baseline {
                continue; // 72 = 4 is "middle" by itself; 73 is 0 with it
            }
            let label = format!("{hn}{vn}{}", 4 * i + j);
            let c = (2000.0 * (4 * i + j) as f64, -3000.0);
            let w = font::text_width(&label, HT);
            let dx = match ha {
                H::Left => -w / 2.0,
                H::Right => w / 2.0,
                _ => 0.0,
            };
            let dy = if *ha == H::Middle {
                0.0
            } else {
                match va {
                    V::Baseline => -HT / 2.0,
                    V::Bottom => -HT / 2.0 - d * HT,
                    V::Middle => 0.0,
                    V::Top => HT / 2.0,
                }
            };
            let at = v3(c.0 + dx, c.1 + dy);
            // left on the baseline is placed by the insertion point; every other one by the alignment point, and the
            // insertion point then is somewhere else on purpose (it must not be used)
            let plain = *ha == H::Left && *va == V::Baseline;
            let mut t = Text::with_value(&label, if plain { at } else { v3(c.0 - 5000.0, c.1 - 900.0) }).with_height(HT);
            t.horizontal_alignment = *ha;
            t.vertical_alignment = *va;
            t.alignment_point = if plain { None } else { Some(at) };
            sheet.doc.add_entity(EntityType::Text(t)).unwrap();
            sheet.circle(&label, c);
        }
    }
    // a centred TEXT turned by 90 degrees
    {
        let c = (0.0, -6000.0);
        let mut t = Text::with_value("R90", v3(c.0, c.1)).with_height(HT).with_rotation(std::f64::consts::FRAC_PI_2);
        t.horizontal_alignment = H::Center;
        t.vertical_alignment = V::Middle;
        t.alignment_point = Some(v3(c.0, c.1));
        sheet.doc.add_entity(EntityType::Text(t)).unwrap();
        sheet.circle("R90", c);
    }
    // an MTEXT of two rows, middle centre: the two rows around the point, a step apart, each centred
    {
        let c = (2000.0, -6000.0);
        let step = font::LINE_STEP * HT;
        let mut m = MText::with_value("A1\\P10", v3(c.0, c.1));
        m.height = HT;
        m.rectangle_width = 0.0;
        m.attachment_point = AttachmentPoint::MiddleCenter;
        sheet.doc.add_entity(EntityType::MText(Box::new(m))).unwrap();
        sheet.circles.push(("A1".into(), (c.0, c.1 + step / 2.0)));
        sheet.circles.push(("10".into(), (c.0, c.1 - step / 2.0)));
        sheet.doc.add_entity(EntityType::Circle(Circle::from_center_radius(v3(c.0, c.1), R))).unwrap();
    }

    let back = through_a_file(&sheet.doc);
    let rows = rows(&back);
    assert_eq!(rows.len(), sheet.circles.len(), "{rows:?}");
    for (label, c) in &sheet.circles {
        let (s, p, h, rot, w) = rows.iter().find(|r| &r.0 == label).unwrap_or_else(|| panic!("no row {label}: {rows:?}"));
        assert!((h - HT).abs() < 1e-9, "{s}: height {h}");
        let m = middle(*p, *h, *rot, *w);
        let off = ((m.0 - c.0).powi(2) + (m.1 - c.1).powi(2)).sqrt();
        assert!(off <= 0.02 * HT, "{s}: the middle of the row is {off:.1} from the middle of its circle ({m:?} vs {c:?})");
    }
}

#[test]
fn fit_and_aligned_texts_run_from_point_to_point() {
    let mut doc = CadDocument::new();
    for (ha, name) in [(H::Fit, "FIT"), (H::Aligned, "ALIGNED")] {
        let mut t = Text::with_value(name, v3(0.0, 0.0)).with_height(HT);
        t.horizontal_alignment = ha;
        t.alignment_point = Some(v3(3000.0, 0.0));
        doc.add_entity(EntityType::Text(t)).unwrap();
    }
    let rows = rows(&through_a_file(&doc));
    for (s, p, h, rot, w) in rows {
        assert!(p[0].abs() < 1e-9 && rot.abs() < 1e-9 && (w - 3000.0).abs() < 1e-9, "{s}: {p:?} {rot} {w}");
        if s == "FIT" {
            assert!((h - HT).abs() < 1e-9, "fit keeps the height: {h}");
        } else {
            let natural = font::text_width("ALIGNED", HT);
            assert!((h - HT * 3000.0 / natural).abs() < 1e-9, "aligned scales the height with the width: {h}");
        }
    }
}

#[test]
fn an_mtext_with_a_width_wraps_at_its_spaces() {
    // letters of 200 mm: two of the words fit into 2000 mm, three do not
    const HM: f64 = 200.0;
    let words = ["Кухня", "Холл", "Коридор"];
    let width = 2000.0;
    let two = font::text_width(&words[..2].join(" "), HM);
    let three = font::text_width(&words.join(" "), HM);
    assert!(two <= width && three > width, "the words are chosen so that two fit: {two} {three}");
    let mut doc = CadDocument::new();
    let mut m = MText::with_value(words.join(" "), v3(0.0, 0.0));
    m.height = HM;
    m.rectangle_width = width;
    m.attachment_point = AttachmentPoint::TopLeft;
    doc.add_entity(EntityType::MText(Box::new(m))).unwrap();
    let rows = rows(&through_a_file(&doc));
    let texts: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(texts, vec!["Кухня Холл", "Коридор"]);
    // the first row hangs from the point, the second a step lower
    assert!((rows[0].1[1] + HM).abs() < 1e-9 && (rows[1].1[1] + HM + font::LINE_STEP * HM).abs() < 1e-9, "{rows:?}");
    // without a width (Sikkatu writes 0) nothing wraps
    let mut doc = CadDocument::new();
    let mut m = MText::with_value(words.join(" "), v3(0.0, 0.0));
    m.height = HM;
    m.rectangle_width = 0.0;
    doc.add_entity(EntityType::MText(Box::new(m))).unwrap();
    assert_eq!(rows_of_text(&through_a_file(&doc)), 1);
}

fn rows_of_text(doc: &CadDocument) -> usize {
    rows(doc).len()
}

#[test]
fn a_table_cell_without_a_height_takes_the_height_of_the_table_style() {
    // acadrust writes no height into the cells (S-DXF finding 5): the reader gives them 0.18. The cell takes the
    // height of the style: the title row, the header row and the data rows of the TABLESTYLE.
    let mut doc = CadDocument::new();
    for o in doc.objects.values_mut() {
        if let ObjectType::TableStyle(ts) = o {
            ts.title_row_style.text_height = 350.0;
            ts.header_row_style.text_height = 300.0;
            ts.data_row_style.text_height = 250.0;
        }
    }
    let mut table = Table::new(v3(0.0, 0.0), 3, 2);
    for c in &mut table.columns {
        c.width = 2000.0;
    }
    for r in &mut table.rows {
        r.height = 600.0;
    }
    for (r, name) in ["Title", "Head", "Data"].iter().enumerate() {
        for c in 0..2 {
            table.rows[r].cells[c] = TableCell::text(&format!("{name}{c}"));
        }
    }
    doc.add_entity(EntityType::Table(Box::new(table))).unwrap();
    let back = through_a_file(&doc);
    let heights: Vec<(String, f64)> = rows(&back).into_iter().map(|r| (r.0, r.2)).collect();
    assert_eq!(heights.len(), 6, "{heights:?}");
    for (s, h) in &heights {
        let want = if s.starts_with("Title") {
            350.0
        } else if s.starts_with("Head") {
            300.0
        } else {
            250.0
        };
        assert!((h - want).abs() < 1e-9, "{s}: {h} instead of {want}");
    }
}

#[test]
fn texts_left_on_their_baseline_keep_their_scene_as_it_was() {
    // a plain text gives no width: the scene of drawings of plain texts does not change
    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Text(Text::with_value("Спальня", v3(10.0, 20.0)).with_height(HT))).unwrap();
    let j = build_scene(&doc).to_json();
    let t = &j["prims"][0];
    assert_eq!(t["p"], serde_json::json!([10.0, 20.0, 0.0]));
    assert!(t.get("w").is_none(), "{t}");
}
