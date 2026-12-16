// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Minimal glTF 2.0 Binary writer (supreme spec 6.5): one node per product,
//! `node.name` = GlobalId, `node.extras` = product facts, `node.matrix` = the
//! product's world placement, one mesh (POSITION f32 + u32 indices) per node,
//! one material per distinct colour (default grey), `doubleSided`. No
//! dependencies beyond `serde_json`.
//!
//! glTF is Y-up, IFC is Z-up. With `up_z = false` a root node rotated by -90
//! degrees about X carries every product, so any glTF viewer shows the model
//! upright; with `up_z = true` the products stay in IFC axes and the choice is
//! recorded in `asset.extras.up`.
use std::collections::HashMap;

use serde_json::{json, Value};

/// One product to write.
pub struct GlbNode<'a> {
    pub name: String,
    pub extras: Value,
    /// Column-major 4x4, product frame -> world (metres).
    pub matrix: [f64; 16],
    /// `x, y, z` per vertex, metres, in the product frame.
    pub positions: &'a [f32],
    /// Three indices per triangle.
    pub indices: &'a [u32],
    /// Surface colour `[r, g, b, a]` in `[0, 1]`; `None` = grey.
    pub rgba: Option<[f32; 4]>,
}

/// What `build_glb` wrote.
pub struct GlbOut {
    pub bytes: Vec<u8>,
    /// Nodes written.
    pub nodes: usize,
    /// Nodes left out because they had no triangles or an index outside the
    /// vertex list (never silently: the caller reports the count).
    pub skipped: usize,
}

const GREY: [f32; 4] = [0.72, 0.72, 0.72, 1.0];

fn finite(x: f64) -> f64 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

fn pad4(buf: &mut Vec<u8>, fill: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(fill);
    }
}

pub fn build_glb(nodes: &[GlbNode<'_>], up_z: bool) -> GlbOut {
    let mut bin: Vec<u8> = Vec::new();
    let mut views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut gltf_nodes: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut material_of: HashMap<[u8; 4], usize> = HashMap::new();
    let mut skipped = 0usize;

    for n in nodes {
        let vcount = n.positions.len() / 3;
        let ok = vcount > 0
            && n.positions.len() % 3 == 0
            && !n.indices.is_empty()
            && n.indices.len() % 3 == 0
            && n.indices.iter().all(|&i| (i as usize) < vcount);
        if !ok {
            skipped += 1;
            continue;
        }

        // POSITION accessor needs min/max (glTF 2.0 3.6.2.4).
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in n.positions.chunks_exact(3) {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }

        let pos_off = bin.len();
        for f in n.positions {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        views.push(json!({"buffer": 0, "byteOffset": pos_off,
            "byteLength": n.positions.len() * 4, "target": 34962}));
        let pos_view = views.len() - 1;
        accessors.push(json!({"bufferView": pos_view, "componentType": 5126,
            "count": vcount, "type": "VEC3",
            "min": [min[0], min[1], min[2]], "max": [max[0], max[1], max[2]]}));
        let pos_acc = accessors.len() - 1;

        let idx_off = bin.len();
        for i in n.indices {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        views.push(json!({"buffer": 0, "byteOffset": idx_off,
            "byteLength": n.indices.len() * 4, "target": 34963}));
        let idx_view = views.len() - 1;
        accessors.push(json!({"bufferView": idx_view, "componentType": 5125,
            "count": n.indices.len(), "type": "SCALAR"}));
        let idx_acc = accessors.len() - 1;

        let rgba = n.rgba.unwrap_or(GREY);
        let key = [
            (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
        let mat = *material_of.entry(key).or_insert_with(|| {
            let f = |b: u8| (b as f64) / 255.0;
            materials.push(json!({
                "pbrMetallicRoughness": {
                    "baseColorFactor": [f(key[0]), f(key[1]), f(key[2]), f(key[3])],
                    "metallicFactor": 0.0,
                    "roughnessFactor": 0.9
                },
                "alphaMode": if key[3] < 255 { "BLEND" } else { "OPAQUE" },
                "doubleSided": true
            }));
            materials.len() - 1
        });

        meshes.push(json!({"name": n.name, "primitives": [{
            "attributes": {"POSITION": pos_acc}, "indices": idx_acc,
            "material": mat, "mode": 4}]}));
        let m: Vec<f64> = n.matrix.iter().map(|&x| finite(x)).collect();
        gltf_nodes.push(json!({"name": n.name, "mesh": meshes.len() - 1,
            "matrix": m, "extras": n.extras}));
    }

    let written = gltf_nodes.len();
    let scene_nodes: Vec<usize> = if up_z {
        (0..written).collect()
    } else {
        let children: Vec<usize> = (0..written).collect();
        let half = std::f64::consts::FRAC_1_SQRT_2;
        gltf_nodes.push(json!({"name": "IFC Z-up to glTF Y-up",
            "rotation": [-half, 0.0, 0.0, half], "children": children}));
        vec![written]
    };

    let mut root = json!({
        "asset": {"version": "2.0", "generator": "SikkatuCAD cadbridge",
                  "extras": {"up": if up_z { "z" } else { "y" }, "units": "metre"}},
        "scene": 0,
        "scenes": [{"nodes": scene_nodes}],
        "nodes": gltf_nodes,
    });
    if written > 0 {
        let obj = root.as_object_mut().unwrap();
        obj.insert("meshes".into(), Value::Array(meshes));
        obj.insert("materials".into(), Value::Array(materials));
        obj.insert("accessors".into(), Value::Array(accessors));
        obj.insert("bufferViews".into(), Value::Array(views));
        obj.insert("buffers".into(), json!([{"byteLength": bin.len()}]));
    }

    let mut json_bytes = serde_json::to_vec(&root).expect("glTF JSON");
    pad4(&mut json_bytes, b' ');
    pad4(&mut bin, 0);

    let has_bin = written > 0;
    let total = 12 + 8 + json_bytes.len() + if has_bin { 8 + bin.len() } else { 0 };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_bytes);
    if has_bin {
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
        out.extend_from_slice(&bin);
    }
    GlbOut { bytes: out, nodes: written, skipped }
}

/// Split a GLB into its JSON document and BIN chunk, checking the header.
/// Used by the tests (and handy for any caller that wants to inspect a file).
pub fn parse_glb(bytes: &[u8]) -> Result<(Value, Vec<u8>), String> {
    if bytes.len() < 20 {
        return Err("too short".into());
    }
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    if u32_at(0) != 0x4654_6C67 {
        return Err("bad magic".into());
    }
    if u32_at(4) != 2 {
        return Err("version is not 2".into());
    }
    if u32_at(8) as usize != bytes.len() {
        return Err("length field does not match".into());
    }
    let jlen = u32_at(12) as usize;
    if u32_at(16) != 0x4E4F_534A || 20 + jlen > bytes.len() {
        return Err("first chunk is not JSON".into());
    }
    let doc: Value = serde_json::from_slice(&bytes[20..20 + jlen]).map_err(|e| e.to_string())?;
    let mut rest = &bytes[20 + jlen..];
    let mut bin = Vec::new();
    if !rest.is_empty() {
        if rest.len() < 8 {
            return Err("truncated second chunk".into());
        }
        let blen = u32::from_le_bytes(rest[0..4].try_into().unwrap()) as usize;
        let btype = u32::from_le_bytes(rest[4..8].try_into().unwrap());
        if btype != 0x004E_4942 || 8 + blen > rest.len() {
            return Err("second chunk is not BIN".into());
        }
        bin = rest[8..8 + blen].to_vec();
        rest = &rest[8 + blen..];
        if !rest.is_empty() {
            return Err("trailing bytes".into());
        }
    }
    Ok((doc, bin))
}
