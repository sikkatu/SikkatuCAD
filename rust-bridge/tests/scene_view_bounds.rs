// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Fix H2: robust initial viewport (`view_bounds`). Device finding: in
// example_2000.dwg an INSERT scaled x3256 makes the extents 3.4 million units
// wide, so the real drawing (and the three ACIS "boxes", the dimensions) was
// fitted into a ~9 px speck and looked "not drawn".
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use cadbridge::scene_emit::build_scene;

fn scene(rel: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel);
    let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("fixture missing: {rel} (run fetch_samples.py)"));
    let doc = DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), DwgReadOptions::default())
        .read()
        .unwrap();
    build_scene(&doc).to_json()
}

#[test]
fn example_2000_gets_a_core_viewport_that_contains_the_real_content() {
    let s = scene("roundtrip/example_2000.dwg");
    let vb: Vec<f64> = s["view_bounds"]
        .as_array()
        .expect("view_bounds must be present: 5 far prims dwarf the drawing")
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let (w, h) = (vb[2] - vb[0], vb[3] - vb[1]);
    assert!(w < 100_000.0 && h < 100_000.0, "core viewport still huge: {vb:?}");
    // REGION 176 (x -6836..-3632), 3DSOLID 2E1 (y up to 14169), REGION 37D, the MTEXT at 6909
    assert!(vb[0] <= -6836.0 && vb[2] >= 6909.0, "x range misses content: {vb:?}");
    assert!(vb[1] <= -3065.0 && vb[3] >= 14169.0, "y range misses content: {vb:?}");
    // plain bounds are untouched (still the honest extents)
    assert!(s["bounds"][0].as_f64().unwrap() < -2.0e6);
}

#[test]
fn ordinary_drawings_keep_plain_extents() {
    for f in [
        "mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg",
        "mep_dwg/SONSBEEK-BG Rio+MV+Hwa.dwg",
        "mep_dwg/SONSBEEK-V1 Sparingen.dwg",
        "mep_dwg/SONSBEEK-V1 Water+Gas+CV.dwg",
        "roundtrip/Point.dwg",
    ] {
        let s = scene(f);
        assert!(s.get("view_bounds").is_none(), "{f}: view_bounds must stay absent, got {}", s["view_bounds"]);
    }
}
