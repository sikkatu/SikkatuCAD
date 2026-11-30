// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Golden scene dumps (spec 10.1 table: tests/golden/*.json) for 3 DXF + 1
// MEP DWG. Until the old Kotlin parser is removed (review item 21) these
// dumps are the comparison baseline for its output (review item 10: 3 DXF +
// 1 MEP). Once the Kotlin parser is gone they act as pure regression: the
// scene JSON must not change without an explicit GOLDEN_UPDATE=1
// regeneration plus human review.
use std::path::PathBuf;

use acadrust::document::CadDocument;
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use acadrust::io::dxf::DxfReader;

use cadbridge::scene_emit::build_scene;

fn read_dxf(path: &std::path::Path) -> CadDocument {
    let bytes = std::fs::read(path).unwrap();
    let reader = DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap();
    reader.read().unwrap()
}

fn read_dwg(path: &std::path::Path) -> CadDocument {
    let bytes = std::fs::read(path).unwrap();
    let mut reader =
        DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), DwgReadOptions::default());
    match reader.read() {
        Ok(d) => d,
        Err(_) => {
            let bytes = std::fs::read(path).unwrap();
            DwgReader::from_stream_with_options(
                std::io::Cursor::new(bytes),
                DwgReadOptions::failsafe(),
            )
            .read()
            .unwrap()
        }
    }
}

fn data(rel: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(rel)
}

fn golden_dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Stable scene dump: pretty-printed Scene JSON (spec 5.1 shape).
fn dump(doc: &CadDocument) -> String {
    let scene = build_scene(doc);
    serde_json::to_string_pretty(&scene.to_json()).unwrap()
}

/// Compact scene fingerprint for large scenes: the repo rule forbids files
/// over 1 MB in git (spec 5.4), so a multi-MB PRIM dump for a real MEP DWG
/// must be summarized instead of committed verbatim. Structure: histograms,
/// primitive count, bounds and a deterministic digest of the full dump.
/// The old Kotlin parser (comparison target of item 10) recomputes the very
/// same digest/summary for the golden check before it is removed (item 21).
fn summary(name: &str, doc: &CadDocument) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let scene = build_scene(doc);
    let full = dump(doc);
    let mut hasher = DefaultHasher::new();
    full.hash(&mut hasher);
    let digest = hasher.finish();
    serde_json::json!({
        "fixture": name,
        "prims": scene.prims.len(),
        "counts": scene.counts,
        "unsupported": scene.unsupported,
        "bounds": scene.bounds.to_vec(),
        "declared_bounds": scene.declared_bounds,
        "truncated": scene.truncated,
        "full_dump_digest": format!("{digest:016x}"),
    })
    .to_string()
}

fn check_or_update(name: &str, actual: &str) {
    let mut path = golden_dir();
    std::fs::create_dir_all(&path).unwrap();
    path.push(format!("{name}.json"));
    if std::env::var("GOLDEN_UPDATE").ok().as_deref() == Some("1") {
        std::fs::write(&path, actual).unwrap();
        eprintln!("GOLDEN updated: {path:?}");
        return;
    }
    assert!(
        path.exists(),
        "golden fixture {:?} missing — run with GOLDEN_UPDATE=1 once and commit the result",
        path
    );
    let expected = std::fs::read_to_string(&path).unwrap();
    if expected != actual {
        // Keep the failure readable: point at the first diverging line.
        let mut line = 1usize;
        for (a, b) in expected.lines().zip(actual.lines()) {
            if a != b {
                panic!("golden {name} diverged at line {line}:\n  expected: {a}\n  actual:   {b}");
            }
            line += 1;
        }
        panic!("golden {name} diverged after common prefix (length mismatch)");
    }
}

#[test]
fn golden_dxf_3dface() {
    let doc = read_dxf(&data("dxf_features/3dface.dxf"));
    check_or_update("dxf_3dface", &dump(&doc));
}

#[test]
fn golden_dxf_dimension_linear() {
    let doc = read_dxf(&data("dxf_features/dimension-linear.dxf"));
    check_or_update("dxf_dimension_linear", &dump(&doc));
}

#[test]
fn golden_dxf_block_instanced() {
    let doc = read_dxf(&data("dxf_features/block-instanced.dxf"));
    check_or_update("dxf_block_instanced", &dump(&doc));
}

#[test]
fn golden_mep_dwg() {
    let doc = read_dwg(&data("mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg"));
    check_or_update(
        "mep_sonsbeek_bg_water_gas_cv",
        &summary("mep_sonsbeek_bg_water_gas_cv", &doc),
    );
}