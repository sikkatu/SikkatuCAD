// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The Kotlin class `CadBridge` binds to these native names; a rename in `src/jni_api.rs` would crash the app at the
// first call, not at the build. The list is kept in `tests/golden/jni_symbols.txt`; CI compares it with the symbols of
// the real `libcadbridge.so` too (`.github/workflows/build-apk.yml`). A deliberate change edits both sides together.
use std::path::Path;

fn golden() -> Vec<String> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/jni_symbols.txt")).unwrap();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

fn declared_in_source() -> Vec<String> {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/jni_api.rs")).unwrap();
    let mut out: Vec<String> = src
        .split("fn Java_")
        .skip(1)
        .map(|rest| {
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            format!("Java_{name}")
        })
        .collect();
    out.sort();
    out
}

#[test]
fn the_jni_entry_points_are_the_ones_the_app_binds_to() {
    let want = golden();
    let mut sorted = want.clone();
    sorted.sort();
    assert_eq!(want, sorted, "the golden list is sorted");
    assert_eq!(declared_in_source(), want, "src/jni_api.rs and tests/golden/jni_symbols.txt differ");
}

#[test]
fn every_native_method_of_the_kotlin_class_has_a_symbol() {
    let kt = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/main/java/com/sikkatu/sikkatucad/CadBridge.kt"))
        .expect("CadBridge.kt");
    let mut natives: Vec<String> = kt
        .lines()
        .filter(|l| l.contains("external fun "))
        .filter_map(|l| l.split("external fun ").nth(1))
        .map(|r| format!("Java_com_sikkatu_sikkatucad_CadBridge_{}", r.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>()))
        .collect();
    natives.sort();
    assert!(!natives.is_empty(), "no `external fun` found in CadBridge.kt");
    assert_eq!(natives, golden(), "the Kotlin native methods and the JNI symbols differ");
}
