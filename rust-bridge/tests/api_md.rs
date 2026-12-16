// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! 1.3.5 (В1): every operation and every action of `edit` has a row of its own in a table of `docs/API.md`. An agent
//! learns the API from `guide` (AGENT.md) and API.md: what they do not name does not exist for it. The lists are read
//! from the sources (`API_OPS`, `GLOBAL_OPS` of `api_global.rs`, `CAD_ACTIONS` of `edit.rs`, `ACTIONS` of
//! `ifc_doc/ifc_edit.rs`), as `messages_sync` reads the messages.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn read(rel: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
}

/// The quoted names of the array `const NAME ... = [ ... ];` of a source, comments left out.
fn list(src: &str, name: &str) -> Vec<String> {
    let start = src.find(&format!("const {name}")).unwrap_or_else(|| panic!("no const {name}"));
    let body_start = start + src[start..].find("= ").unwrap();
    let end = body_start + src[body_start..].find("];").unwrap();
    let body = &src[body_start..end];
    body.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(|l| l.split('"').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>())
        .filter(|n| n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !n.is_empty())
        .collect()
}

/// The names in back quotes in the first cell of every row of a table.
fn rows(md: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in md.lines().filter(|l| l.starts_with("| `")) {
        let first = line.split('|').nth(1).unwrap_or("");
        for part in first.split('`').skip(1).step_by(2) {
            out.insert(part.to_string());
        }
    }
    out
}

#[test]
fn api_md_lists_every_op() {
    let md = read("../docs/API.md");
    let have = rows(&md);
    let global = read("src/api_global.rs");
    let groups = [
        ("API_OPS", list(&global, "API_OPS")),
        ("GLOBAL_OPS", list(&global, "GLOBAL_OPS")),
        ("CAD_ACTIONS", list(&read("src/edit.rs"), "CAD_ACTIONS")),
        ("ACTIONS (IFC)", list(&read("src/ifc_doc/ifc_edit.rs"), "ACTIONS")),
    ];
    let mut missing = Vec::new();
    for (what, names) in &groups {
        assert!(names.len() > 10, "{what}: the list was not read ({names:?})");
        for n in names {
            if !have.contains(n) {
                missing.push(format!("{what}: {n}"));
            }
        }
    }
    assert!(missing.is_empty(), "docs/API.md has no table row for:\n{}", missing.join("\n"));
}
