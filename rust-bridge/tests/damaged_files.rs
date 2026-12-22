// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A drawing that did not arrive whole, or that was spoiled on the way, is an error in words a person understands. It
// must not open as an empty sheet or without a part of its objects, and it must not end the process. The damaged
// copies are made here, from the samples.
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use acadrust::io::dwg::{DwgReader, DwgWriter};
use acadrust::types::DxfVersion;
use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

const DAMAGED: &str = "ERR:the file is damaged or was not downloaded completely";

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn data(rel: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)).unwrap()
}

/// `cb_open` and `scene`, as the app opens a file: what is drawn, or the text of the error.
fn drawn(bytes: &[u8], name: &str) -> Result<Vec<Value>, String> {
    let dir = std::env::temp_dir().join(format!("cadbridge_damaged_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // the tests run side by side
    static COPY: AtomicUsize = AtomicUsize::new(0);
    let path = dir.join(format!("{}-{name}", COPY.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, bytes).unwrap();
    let opened = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr()));
    let _ = std::fs::remove_file(&path);
    if opened.starts_with("ERR:") {
        return Err(opened);
    }
    let id: u64 = opened.parse().expect("session id");
    let request = CString::new(json!({"op": "scene", "session": id}).to_string()).unwrap();
    let mut reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
    cb_close(id);
    assert_eq!(reply["ok"], true, "{name}");
    let Value::Array(prims) = reply["data"]["prims"].take() else { panic!("no scene of {name}") };
    Ok(prims)
}

/// A whole DWG of every version that opens: each has a layout of its own, or marks of its own to tell damage by.
fn whole_dwgs() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = [
        "roundtrip/example_2000.dwg",
        "roundtrip/example_2018.dwg",
        "roundtrip/Point.dwg",
        "mep_dwg/SONSBEEK-V1 Sparingen.dwg",
    ]
    .iter()
    .map(|rel| (rel.rsplit('/').next().unwrap().to_string(), data(rel)))
    .collect();
    let source = data("mep_dwg/SONSBEEK-V1 Sparingen.dwg");
    let mut doc = DwgReader::from_stream(std::io::Cursor::new(source)).read().unwrap();
    for (version, name) in [
        (DxfVersion::AC1014, "r14.dwg"),
        (DxfVersion::AC1018, "r2004.dwg"),
        (DxfVersion::AC1021, "r2007.dwg"),
        (DxfVersion::AC1027, "r2013.dwg"),
    ] {
        doc.version = version;
        out.push((name.to_string(), DwgWriter::write_to_vec(&doc).unwrap()));
    }
    out
}

#[test]
fn a_whole_dwg_of_every_version_opens() {
    for (name, bytes) in whole_dwgs() {
        let prims = drawn(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!prims.is_empty(), "{name} is empty");
        // something behind the end (a mail program, a file system) does no harm
        let mut longer = bytes;
        longer.extend_from_slice(&[0; 700]);
        assert_eq!(drawn(&longer, &name).unwrap().len(), prims.len(), "{name} with a tail");
    }
}

#[test]
fn a_dwg_that_was_not_downloaded_completely_is_refused() {
    for (name, bytes) in whole_dwgs() {
        for percent in [99, 90, 50, 10] {
            let part = bytes.len() * percent / 100;
            let cut = drawn(&bytes[..part], &name);
            assert_eq!(cut.unwrap_err(), DAMAGED, "{percent} % of {name}");
            // the room for the file was made at once, and its end never came
            let mut empty_end = bytes.clone();
            empty_end[part..].fill(0);
            let short = drawn(&empty_end, &name);
            assert_eq!(short.unwrap_err(), DAMAGED, "{percent} % of {name}, the rest zeros");
        }
    }
    assert_eq!(drawn(b"", "nothing.dwg").unwrap_err().get(..4), Some("ERR:"));
}

#[test]
fn a_spoiled_dwg_is_an_error_or_the_same_drawing() {
    // the numbers of a linear congruential generator: the same damages on every run
    let mut seed = 20_261_222u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let mut refused = 0;
    let mut tried = 0;
    for (name, bytes) in whole_dwgs() {
        let whole = drawn(&bytes, &name).unwrap();
        for _ in 0..25 {
            let mut spoiled = bytes.clone();
            // past the first bytes, which name the version
            let at = 0x15 + next(bytes.len() - 0x40);
            for b in &mut spoiled[at..at + 16] {
                *b ^= next(255) as u8 + 1;
            }
            tried += 1;
            match drawn(&spoiled, &name) {
                Err(e) => {
                    assert!(!e.contains("panic"), "{name} at {at}: {e}");
                    refused += 1;
                }
                // the picture for the file list, or room between the sections: nothing of the drawing
                Ok(prims) => assert_eq!(prims, whole, "{name} spoiled at {at} opens as another drawing"),
            }
        }
    }
    assert!(refused * 2 > tried, "{refused} of {tried} refused");
}

#[test]
fn a_damage_that_ended_the_process_is_an_error() {
    // Sixteen bytes of 0xFF at each of these places made `acadrust` 0.5.5 ask for 151 TB of memory or more at once: the
    // process ended, and the app with it.
    let bytes = data("roundtrip/example_2018.dwg");
    for at in [40_000, 40_004, 40_024] {
        let mut spoiled = bytes.clone();
        spoiled[at..at + 16].fill(0xFF);
        assert_eq!(drawn(&spoiled, "spoiled.dwg").unwrap_err(), DAMAGED, "{at}");
    }
}

#[test]
fn a_dxf_that_was_not_downloaded_completely_is_refused() {
    for rel in ["roundtrip/example_2018.dxf", "dxf_features/3dface.dxf", "dxf_features/points.dxf"] {
        let bytes = data(rel);
        let name = rel.rsplit('/').next().unwrap();
        for percent in [99, 90, 50, 10] {
            let part = bytes.len() * percent / 100;
            // in the middle of a line, and between two of them
            let line = part + bytes[part..].iter().position(|b| *b == b'\n').unwrap() + 1;
            for end in [part, line] {
                assert_eq!(drawn(&bytes[..end], name).unwrap_err(), DAMAGED, "{end} bytes of {name}");
            }
        }
    }
    assert_eq!(drawn(b"", "nothing.dxf").unwrap_err(), DAMAGED);
    assert_eq!(drawn(&[0; 4096], "zeros.dxf").unwrap_err(), DAMAGED);
}

#[test]
fn a_model_space_that_lost_its_name_is_shown() {
    // `example_r14.dxf` of LibreDWG has the record of its model space under the name `*U`, and opened as an empty sheet
    for rel in ["roundtrip/example_2000.dxf", "dxf_features/dimension_in_block.dxf", "dxf_features/points.dxf"] {
        let text = String::from_utf8_lossy(&data(rel)).into_owned();
        assert!(text.contains("*Model_Space"), "{rel}");
        let named = drawn(text.as_bytes(), "named.dxf").unwrap();
        let unnamed = drawn(text.replace("*Model_Space", "*U").as_bytes(), "unnamed.dxf").unwrap();
        assert!(!named.is_empty(), "{rel}");
        assert_eq!(unnamed, named, "{rel}");
    }
}

#[test]
fn a_dwg_older_than_the_ones_that_open_says_so() {
    for version in ["AC1.50", "AC2.10", "AC1003"] {
        let mut bytes = version.as_bytes().to_vec();
        bytes.resize(4000, 0);
        assert_eq!(
            drawn(&bytes, "old.dwg").unwrap_err(),
            format!("ERR:a DWG of version {version} is not supported: save it as a newer DWG or as DXF")
        );
    }
}

#[test]
fn the_api_answers_with_a_code_and_the_reason() {
    let whole = data("roundtrip/Point.dwg");
    let mut old = b"AC1.50".to_vec();
    old.resize(4000, 0);
    let dir = std::env::temp_dir().join(format!("cadbridge_damaged_api_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (bytes, code, words) in [
        (&whole[..whole.len() / 2], "model_broken", DAMAGED.trim_start_matches("ERR:")),
        (&old, "not_supported_for_format", "a DWG of version AC1.50 is not supported: save it as a newer DWG or as DXF"),
    ] {
        let path = dir.join("drawing.dwg");
        std::fs::write(&path, bytes).unwrap();
        let (status, reply) = cadbridge::api_global::call(&json!({"op": "open", "path": path}).to_string(), true);
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!((status, &reply["error"]["code"], &reply["error"]["msg"]), (422, &json!(code), &json!(words)), "{reply}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_drawing_of_forty_thousand_objects_opens_at_once() {
    // with `acadrust` 0.5.5 the time grew with the square of the number of objects: 7 s for these, minutes for 170,000
    let mut text = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for i in 0..40_000 {
        let (x, y) = (i % 400 * 10, i / 400 * 10);
        text.push_str(&format!(
            "0\nLINE\n5\n{:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n10\n{x}.0\n20\n{y}.0\n30\n0.0\n11\n{}.0\n21\n{}.0\n31\n0.0\n",
            0x100 + i,
            x + 8,
            y + 5
        ));
    }
    text.push_str("0\nENDSEC\n0\nEOF\n");
    let path = std::env::temp_dir().join(format!("cadbridge_forty_thousand_{}.dxf", std::process::id()));
    std::fs::write(&path, &text).unwrap();
    let name = CString::new(path.to_str().unwrap()).unwrap();
    let started = std::time::Instant::now();
    let opened = take(cb_open(name.as_ptr()));
    let took = started.elapsed();
    let id: u64 = opened.parse().expect("session id");
    cb_close(id);
    let _ = std::fs::remove_file(&path);
    assert!(took.as_secs_f64() < 3.0, "{took:?}");
}
