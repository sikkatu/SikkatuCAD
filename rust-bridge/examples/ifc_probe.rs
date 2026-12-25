// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Spike (PR 3): checks that `openbim-ifc` reads an IFC file and builds
//! product meshes. Not part of the app; run it on a host or build it for
//! Android to prove the dependency links.
//!
//!     cargo run --release --example ifc_probe -- path/to/model.ifc [...]
//!
//! Output, one block per file (machine-greppable `key=value`):
//!     file=… products=… meshes=… empty=… failures=… triangles=… read_ms=… mesh_ms=…
//! Each failure is also printed to stderr as `FAIL <IfcClass>: <reason>`.
//! Exit code: 0 when every file was read, 1 when at least one could not be.

use std::path::Path;
use std::time::Instant;

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: ifc_probe <file.ifc> [more.ifc ...]");
        std::process::exit(2);
    }
    let mut unreadable = 0;
    for path in &paths {
        let t0 = Instant::now();
        let model = match ifc::read_path(Path::new(path)) {
            Ok(m) => m,
            Err(e) => {
                println!("file={path} read=FAILED");
                eprintln!("READ-FAIL {path}: {e}");
                unreadable += 1;
                continue;
            }
        };
        let read_ms = t0.elapsed().as_millis();

        let t1 = Instant::now();
        let res = ifc::product_meshes(&model, None);
        let mesh_ms = t1.elapsed().as_millis();

        let (mut meshes, mut empty, mut failures, mut triangles) = (0usize, 0usize, 0usize, 0usize);
        for (id, r) in &res {
            match r {
                Ok(m) if m.indices.is_empty() => empty += 1,
                Ok(m) => {
                    meshes += 1;
                    triangles += m.indices.len() / 3;
                }
                Err(e) => {
                    failures += 1;
                    let class = model
                        .get(*id)
                        .map(|x| x.type_name.to_string())
                        .unwrap_or_else(|| "?".into());
                    eprintln!("FAIL {class}: {e}");
                }
            }
        }
        println!(
            "file={path} products={} meshes={meshes} empty={empty} failures={failures} \
             triangles={triangles} read_ms={read_ms} mesh_ms={mesh_ms}",
            res.len()
        );
    }
    std::process::exit(if unreadable == 0 { 0 } else { 1 });
}
