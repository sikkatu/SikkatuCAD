// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Block D: DXF text now reaches the screen through the Rust scene, so
// `scene_build::plain_text` must clean MTEXT exactly like the Kotlin twin
// `plainCadText` (DocumentParser.kt), which still cleans the raw texts of the
// translation panel and decides in DxfLosslessEditor whether a text was edited.
// The expected strings below are the output of the Kotlin function for the
// same inputs (run on the JVM); keep both implementations and this table in step.
use cadbridge::scene_build::plain_text;

const CASES: &[(&str, &str)] = &[
    (r#"{\fArial|b0|i0;Hello}"#, "Hello"),
    (r#"Line1\PLine2"#, "Line1\nLine2"),
    (r#"\Lunderlined\l text"#, "underlined text"),
    (r#"\Ooverline\o x"#, "overline x"),
    (r#"\Kstrike\k x"#, "strike x"),
    (r#"\H2.5x;big \W0.8;narrow"#, "big narrow"),
    (r#"\pxqc;paragraph"#, "paragraph"),
    (r#"\A1;text"#, "text"),
    (r#"\A1{braceless}"#, "braceless"),
    (r#"\S1^2;"#, "1/2"),
    (r#"\S1^;"#, "1"),
    (r#"\So^;"#, "°"),
    (r#"\SО^;"#, "°"),
    (r#"\S1/2;"#, "1/2"),
    (r#"a%%db %%Dc %%cd %%Ce %%pf %%Pg"#, "a°b °c Ød Øe ±f ±g"),
    (r#"a~b"#, "a b"),
    (r#"200\~mm"#, "200 mm"),
    (r#"\{literal\}"#, "literal"),
    (r#"{\C1;red {\C2;nested} red}"#, "red nested red"),
    (r#"\Q15;oblique\Tx;"#, "oblique"),
    (r#"\fArial;\H3;Big\P\fGOST|b1;next"#, "Big\nnext"),
    (r#"\Nbreak"#, "break"),
    (r#"plain text"#, "plain text"),
    (r#"  padded  "#, "padded"),
    (r#"\P"#, ""),
    (r#"x\P\Py"#, "x\n\ny"),
    (r#"\L\l"#, ""),
    (r#"\S10^20;\S3^;\S^4;"#, "10/203/4"),
    (r#"108\U+00B0"#, "108°"),
    (r#"\A1;\U+22052.3794"#, "∅2.3794"),
    (r#"{\fArial;\U+0394t} = 5\U+2103 \U+12"#, "Δt = 5℃ +12"),
];

#[test]
fn plain_text_matches_the_kotlin_twin() {
    let mut bad = Vec::new();
    for (input, expected) in CASES {
        let got = plain_text(input);
        if got != *expected {
            bad.push(format!("{input:?}: expected {expected:?}, got {got:?}"));
        }
    }
    assert!(bad.is_empty(), "plain_text differs from the Kotlin twin:\n{}", bad.join("\n"));
}
