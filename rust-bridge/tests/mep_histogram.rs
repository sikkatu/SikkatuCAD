// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// mep_histogram (spec 5.4): sweep the real-world DWG fixtures in
// tests/data/mep_dwg (*.dwg) and tests/data/roundtrip (example_*.dwg,
// Point.dwg), printing the source-type `counts` and `unsupported` histograms
// for each. Must never panic (catch_unwind per file) and never truncate.
use acadrust::document::CadDocument;
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use cadbridge::scene_emit::build_scene;

fn read_dwg(path: &std::path::Path) -> CadDocument {
    let bytes = std::fs::read(path).unwrap();
    let mut reader =
        DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), DwgReadOptions::default());
    match reader.read() {
        Ok(d) => d,
        Err(_) => {
            let bytes = std::fs::read(path).unwrap();
            let mut retry = DwgReader::from_stream_with_options(
                std::io::Cursor::new(bytes),
                DwgReadOptions::failsafe(),
            );
            retry.read().unwrap()
        }
    }
}

struct FileHist {
    name: String,
    prims: usize,
    counts: std::collections::HashMap<String, usize>,
    unsupported: std::collections::HashMap<String, usize>,
}

fn sweep_dir(root: &std::path::Path, label: &str) -> Vec<FileHist> {
    let mut files = Vec::new();
    if !root.exists() {
        panic!(
            "[{label}] fixtures not present. Run the CI fetch step first: \
             python3 tests/data/fetch_samples.py tests/data \
             (review item 7: tests must hard-fail on missing fixtures, never skip silently)"
        );
    }
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let is_dwg = path.extension().map(|x| x == "dwg").unwrap_or(false);
        if !is_dwg {
            continue;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let res = std::panic::catch_unwind(|| {
            let doc = read_dwg(&path);
            let scene = build_scene(&doc);
            (scene.truncated, scene.prims.len(), scene.counts, scene.unsupported)
        });
        assert!(res.is_ok(), "[{label}] panic while processing {name}");
        let (truncated, prims, counts, unsupported) = res.unwrap();
        assert!(!truncated, "[{label}] {name}: scene unexpectedly truncated");
        println!(
            "[{label}] {name}: prims={prims} counts={counts:?} unsupported={unsupported:?}"
        );
        files.push(FileHist {
            name,
            prims,
            counts,
            unsupported,
        });
    }
    files
}

#[test]
fn mep_histogram_sweeps_real_dwg_fixtures() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mep = root.join("mep_dwg");
    let roundtrip = root.join("roundtrip");
    let mep_files = sweep_dir(&mep, "mep_dwg");
    let roundtrip_files = sweep_dir(&roundtrip, "roundtrip");
    // Review item 8: this is a real regression test now. The four Sonsbeek
    // MEP drawings must process with exactly OLE2FRAME in unsupported
    // (spec 5.4: "единственная нерисуемая сущность — Ole2Frame ... по 2 штуки
    // в каждом файле"), 2 per file, while INSERT (48) and DIMENSION (16),
    // documented in 5.4, must expand into primitives rather than falling
    // into unsupported (items 2, 6).
    assert_eq!(mep_files.len(), 4, "all four Sonsbeek MEP DWG fixtures must be processed");
    for f in &mep_files {
        assert!(
            f.unsupported.len() == 1 &&
                f.unsupported.contains_key("OLE2FRAME") &&
                f.unsupported["OLE2FRAME"] == 2,
            "{}: unsupported must be exactly {{OLE2FRAME: 2}} (spec 5.4), got {:?}",
            f.name, f.unsupported
        );
        assert_eq!(
            f.counts.get("INSERT").copied().unwrap_or(0), 48,
            "{}: INSERT source count must stay 48 (spec 5.4)", f.name
        );
        assert_eq!(
            f.counts.get("DIMENSION").copied().unwrap_or(0), 16,
            "{}: DIMENSION source count must stay 16 (spec 5.4)", f.name
        );
        assert!(f.prims > 0, "{}: must yield scene primitives", f.name);
    }
    println!(
        "mep_histogram done: {} mep_dwg files, {} roundtrip files",
        mep_files.len(),
        roundtrip_files.len()
    );
}