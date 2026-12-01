// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// PR 3 spike guard: the reference house must keep producing the numbers the
// supreme spec (6.1) was written from. If a future `openbim-ifc` bump moves
// them, this test fails and someone has to look before phase 3 builds on it.
use std::path::Path;

#[test]
fn fzk_haus_reads_and_meshes_as_in_spec() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ref_ifc/AC20-FZK-Haus.ifc");
    let model = ifc::read_path(&path).expect("AC20-FZK-Haus.ifc must be readable");
    let res = ifc::product_meshes(&model, None);

    let (mut meshes, mut empty, mut failures, mut triangles) = (0usize, 0usize, 0usize, 0usize);
    for (_, r) in &res {
        match r {
            Ok(m) if m.indices.is_empty() => empty += 1,
            Ok(m) => {
                meshes += 1;
                triangles += m.indices.len() / 3;
            }
            Err(_) => failures += 1,
        }
    }
    assert_eq!(res.len(), 121, "products");
    assert_eq!(meshes, 107, "products with a mesh");
    assert_eq!(empty, 14, "products without geometry (IfcAnnotation)");
    assert_eq!(failures, 0, "failures");
    assert_eq!(triangles, 22_272, "triangles");
}
