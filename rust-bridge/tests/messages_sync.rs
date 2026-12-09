// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The words of the app's screens in Russian and Chinese (`CoreMessages.kt`) are tied to the English texts of the core by
// the text itself. When a message below changes in Rust, the rule that says it in another language must change with it:
// this test fails until it does.
use std::fs;
use std::path::Path;

fn read_rust(dir: &Path, out: &mut String) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_rust(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&fs::read_to_string(&path).unwrap());
            out.push('\n');
        }
    }
}

/// The text of the Kotlin string literal that starts right after `Rule("`, escapes undone.
fn kotlin_literal(rest: &str) -> String {
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.push(chars.next().unwrap_or('\\')),
            c => out.push(c),
        }
    }
    out
}

#[test]
fn every_rule_of_the_message_catalog_names_a_message_the_core_still_writes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalog = root.join("../app/src/main/java/com/sikkatu/sikkatucad/CoreMessages.kt");
    let Ok(kotlin) = fs::read_to_string(&catalog) else {
        return; // the crate is built without the app beside it
    };
    let mut sources = String::new();
    read_rust(&root.join("src"), &mut sources);
    let mut rules = 0;
    for line in kotlin.lines() {
        let Some(rest) = line.trim_start().strip_prefix("Rule(\"") else { continue };
        let text = kotlin_literal(rest);
        // the text as it stands in a Rust source file: quotes and backslashes escaped, inside the quotes of the literal
        let as_written = format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        assert!(
            sources.contains(&as_written),
            "CoreMessages.kt says a message that the core does not write any more: {text}"
        );
        rules += 1;
    }
    assert!(rules >= 40, "the catalog looks empty: {rules} rules");
}
