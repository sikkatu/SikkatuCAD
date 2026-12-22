// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The colour picker of the app (`AciPalette.kt`), the drawing on the screen and a saved file must show the same colour
// for the same index. `acadrust` 0.6 has other colours for 192 of the 256 indexes; the core keeps those of AutoCAD.
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Line};
use acadrust::types::Color;
use cadbridge::{aci, scene::Prim, scene_emit::build_scene};
use std::path::Path;

#[test]
fn the_palette_of_the_app_is_the_one_of_the_core() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/main/java/com/sikkatu/sikkatucad/AciPalette.kt");
    let Ok(kotlin) = std::fs::read_to_string(&file) else {
        return; // the crate is built without the app beside it
    };
    let table = kotlin.split("intArrayOf(").nth(1).and_then(|t| t.split(')').next()).expect("the table");
    let app: Vec<String> = table.split(',').map(|x| x.trim().to_owned()).collect();
    let core: Vec<String> = aci::RGB.iter().map(|c| format!("0x{c:06X}")).collect();
    assert_eq!(app, core);
}

#[test]
fn an_index_is_drawn_in_the_colour_of_autocad() {
    // the ten tones of the red hue: the full colour and four darker ones, each with its pastel
    let red = [0xFF0000, 0xFF7F7F, 0xA50000, 0xA55252, 0x7F0000, 0x7F3F3F, 0x4C0000, 0x4C2626, 0x260000, 0x261313];
    let mut doc = CadDocument::new();
    for i in 0..10 {
        let mut l = Line::from_coords(0.0, f64::from(i), 0.0, 1.0, f64::from(i), 0.0);
        l.common.color = Color::Index(10 + i as u8);
        doc.add_entity(EntityType::Line(l)).unwrap();
    }
    let shown: Vec<u32> = build_scene(&doc)
        .prims
        .iter()
        .map(|p| match p {
            Prim::Line { meta, .. } => meta.col,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(shown, red);
}
