// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C10: every ready element of the palette has its picture on the app's buttons. The palette lives in the core
// (`assets/palette.json`), the pictures in the app (`ic_p_<icon>.xml`, listed in `PaletteIcons.kt`): this test ties
// the two, as `messages_sync` ties the core's messages to their translations.
use std::fs;
use std::path::Path;

#[test]
fn every_item_of_the_palette_has_its_picture_in_the_app() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let palette: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("assets/palette.json")).unwrap()).unwrap();
    let app = root.join("../app/src/main");
    let Ok(table) = fs::read_to_string(app.join("java/com/sikkatu/sikkatucad/PaletteIcons.kt")) else {
        return; // the crate is built without the app beside it
    };
    let mut n = 0;
    for cat in palette["categories"].as_array().unwrap() {
        for item in cat["items"].as_array().unwrap() {
            let icon = item["icon"].as_str().unwrap();
            let file = app.join(format!("res/drawable/ic_p_{icon}.xml"));
            assert!(file.is_file(), "{}: no picture {}", item["id"], file.display());
            let xml = fs::read_to_string(&file).unwrap();
            assert!(
                xml.contains("android:pathData=") && xml.contains("android:viewportWidth=\"24\""),
                "{}",
                file.display()
            );
            let line = format!("\"{icon}\" to R.drawable.ic_p_{icon}");
            assert!(table.contains(&line), "PaletteIcons.kt has no line {line}");
            n += 1;
        }
    }
    assert!(n >= 50, "{n}");
}
