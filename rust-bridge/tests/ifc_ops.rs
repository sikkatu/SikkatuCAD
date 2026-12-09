// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 3 (supreme spec 6.3-6.6): an IFC file opened through the C ABI behaves
// like a document of its own kind. Everything here goes through `cb_open` /
// `cb_call` / `cb_call_bytes`, exactly as the Kotlin side will.
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::{
    cb_call, cb_call_bytes, cb_close, cb_extract_texts, cb_free_bytes, cb_free_string, cb_open,
    cb_save_dxf, cb_source_format,
};
use serde_json::Value;

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null(), "bridge returned a null string");
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn fzk() -> PathBuf {
    data_dir().join("ref_ifc/AC20-FZK-Haus.ifc")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cadbridge_ifc_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn open(path: &Path) -> u64 {
    let raw = take(cb_open(c(path.to_str().unwrap()).as_ptr()));
    raw.parse::<u64>()
        .unwrap_or_else(|_| panic!("cb_open({}) failed: {raw}", path.display()))
}

/// Full envelope of a request.
fn call(id: u64, req: &str) -> Value {
    let raw = take(cb_call(id, c(req).as_ptr()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("reply is not JSON ({e}): {raw}"))
}

/// `data` of a request that must succeed.
fn ok(id: u64, req: &str) -> Value {
    let v = call(id, req);
    assert_eq!(v["ok"], Value::Bool(true), "{req} failed: {v}");
    v["data"].clone()
}

/// Error code of a request that must fail.
fn code(id: u64, req: &str) -> String {
    let v = call(id, req);
    assert_eq!(v["ok"], Value::Bool(false), "{req} unexpectedly succeeded: {v}");
    v["error"]["code"].as_str().unwrap_or("").to_string()
}

fn bytes_of(id: u64, req: &str) -> Vec<u8> {
    let buf = cb_call_bytes(id, c(req).as_ptr());
    let out = if buf.ptr.is_null() || buf.len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec()
    };
    cb_free_bytes(buf);
    out
}

fn guids_of_scene(id: u64) -> BTreeSet<String> {
    let scene = ok(id, r#"{"op":"scene"}"#);
    scene["elements"]
        .as_array()
        .expect("scene.elements")
        .iter()
        .map(|e| e["guid"].as_str().expect("element guid").to_string())
        .collect()
}

fn class_map(info: &Value) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = info["classes"]
        .as_array()
        .expect("info.classes")
        .iter()
        .map(|e| (e["class"].as_str().unwrap().to_string(), e["count"].as_u64().unwrap()))
        .collect();
    v.sort();
    v
}

// ---------------------------------------------------------------- opening

#[test]
fn open_detects_ifc_by_content_not_by_name() {
    // Same bytes under a misleading name and under none: still IFC (6.3).
    for name in ["model.dxf", "model.dwg", "model"] {
        let copy = scratch(name);
        std::fs::copy(fzk(), &copy).unwrap();
        let id = open(&copy);
        assert_eq!(take(cb_source_format(id)), "ifc", "{name}");
        assert_eq!(ok(id, r#"{"op":"ping"}"#)["pong"], Value::Bool(true));
        cb_close(id);
    }
}

#[test]
fn garbage_that_only_looks_like_ifc_is_an_error_not_a_panic() {
    let p = scratch("not_really.ifc");
    std::fs::write(&p, b"ISO-10303-21;\nHEADER;\nthis is not a model\n").unwrap();
    let raw = take(cb_open(c(p.to_str().unwrap()).as_ptr()));
    assert!(raw.starts_with("ERR:"), "expected an error, got {raw}");
    assert!(raw.contains("ifc"), "the message should say it was the IFC reader: {raw}");
}

#[test]
fn ifczip_and_ifcxml_are_named_not_mistaken_for_dxf() {
    let zip = scratch("model.ifczip");
    std::fs::write(&zip, b"PK\x03\x04 pretend archive").unwrap();
    let raw = take(cb_open(c(zip.to_str().unwrap()).as_ptr()));
    assert!(raw.starts_with("ERR:") && raw.contains("ifcZIP"), "{raw}");

    let xml = scratch("model.ifcxml");
    std::fs::write(&xml, b"\xEF\xBB\xBF  <?xml version=\"1.0\"?><ifcXML/>").unwrap();
    let raw = take(cb_open(c(xml.to_str().unwrap()).as_ptr()));
    assert!(raw.starts_with("ERR:") && raw.contains("ifcXML"), "{raw}");
}

// ------------------------------------------------------------ read-only ops

#[test]
fn info_describes_the_reference_house() {
    let id = open(&fzk());
    let info = ok(id, r#"{"op":"info"}"#);
    assert_eq!(info["format"], "ifc");
    assert_eq!(info["schema"], "IFC4");
    assert_eq!(info["entities"], 44_249);
    assert_eq!(info["length_unit"]["name"], "METRE");
    assert_eq!(info["length_unit"]["to_metre"], 1.0);
    assert_eq!(info["project"]["name"], "Projekt-FZK-Haus");
    assert_eq!(info["project"]["class"], "IfcProject");
    assert_eq!(info["sites"], 1);
    assert_eq!(info["buildings"], 1);
    let storeys = info["storeys"].as_array().unwrap();
    assert_eq!(storeys.len(), 2);
    let names: Vec<&str> = storeys.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Erdgeschoss") && names.contains(&"Dachgeschoss"), "{names:?}");
    let classes = class_map(&info);
    let walls = classes.iter().find(|(k, _)| k == "IfcWallStandardCase").map(|x| x.1);
    assert_eq!(walls, Some(13), "pretty schema names, not upper case");
    cb_close(id);
}

#[test]
fn tree_nests_project_site_building_storeys() {
    let id = open(&fzk());
    let tree = ok(id, r#"{"op":"tree"}"#);
    assert_eq!(tree["orphans"], 0);
    assert_eq!(tree["anomalies"], 0);
    let roots = tree["roots"].as_array().unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0]["kind"], "project");
    let text = tree.to_string();
    for needle in ["Erdgeschoss", "Dachgeschoss", "Haustuer"] {
        assert!(text.contains(needle), "tree must mention {needle}");
    }
    cb_close(id);
}

#[test]
fn find_and_get_agree_with_each_other() {
    let id = open(&fzk());
    let found = ok(id, r#"{"op":"find","selector":"IfcDoor"}"#);
    assert_eq!(found["total"], 5);
    let items = found["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    let door = items
        .iter()
        .find(|i| i["name"] == "Haustuer")
        .expect("Haustuer among the doors");
    let guid = door["guid"].as_str().unwrap();
    assert_eq!(guid, "2jTRqchjf7oB0yhQ6462T0");

    let got = ok(id, &format!(r#"{{"op":"get","guid":"{guid}"}}"#));
    assert_eq!(got["class"], "IfcDoor");
    assert_eq!(got["name"], "Haustuer");
    assert_eq!(got["guid"], guid);
    assert_eq!(got["storey"]["name"], "Erdgeschoss");
    assert_eq!(got["container"]["class"], "IfcBuildingStorey");
    assert_eq!(got["type"]["class"], "IfcDoorType");
    assert!(got["attributes"].as_array().map_or(false, |a| !a.is_empty()));
    assert!(got["property_sets"].is_array() && got["quantity_sets"].is_array());

    // The numeric id from `find` works as well.
    let by_id = ok(id, &format!(r#"{{"op":"get","id":{}}}"#, door["id"]));
    assert_eq!(by_id["guid"], guid);
    cb_close(id);
}

#[test]
fn bad_requests_get_the_right_error_codes() {
    let id = open(&fzk());
    assert_eq!(code(id, r#"{"op":"get","guid":"0000000000000000000000"}"#), "not_found");
    assert_eq!(code(id, r#"{"op":"get","guid":"not a guid"}"#), "bad_args");
    assert_eq!(code(id, r#"{"op":"get"}"#), "bad_args");
    assert_eq!(code(id, r#"{"op":"get","id":999999999}"#), "not_found");
    assert_eq!(code(id, r#"{"op":"find","selector":"IfcWall["}"#), "bad_args");
    assert_eq!(code(id, r#"{"op":"find"}"#), "bad_args");
    assert_eq!(code(id, r#"{"op":"nope"}"#), "bad_args");
    assert_eq!(code(id, "{}"), "bad_args");
    assert_eq!(code(id, "{oops"), "bad_args");
    assert_eq!(code(id, r#"{"op":"save"}"#), "bad_args");
    assert_eq!(code(id, r#"{"op":"glb","up":"sideways"}"#), "bad_args");
    assert_eq!(code(999_999_999, r#"{"op":"ping"}"#), "no_session");
    cb_close(id);
}

#[test]
fn validate_reports_the_known_findings_of_the_reference_house() {
    let id = open(&fzk());
    let v = ok(id, r#"{"op":"validate"}"#);
    assert_eq!(v["conformant"], false);
    assert_eq!(v["counts"]["errors"], 5);
    let errors = v["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 5);
    for e in errors {
        assert_eq!(e["rule"], "structure.required.missing");
        assert!(e["guid"].is_string() && e["path"].is_string() && e["msg"].is_string());
    }
    cb_close(id);
}

// -------------------------------------------------------------- mesh_report

#[test]
fn mesh_report_matches_the_spec_numbers() {
    let id = open(&fzk());
    let r = ok(id, r#"{"op":"mesh_report"}"#);
    let t = &r["totals"];
    assert_eq!(t["products"], 121);
    assert_eq!(t["ok"], 107);
    assert_eq!(t["empty"], 14);
    assert_eq!(t["failed"], 0);
    let tri = t["triangles"].as_u64().unwrap() as f64;
    assert!((tri - 22_272.0).abs() <= 22_272.0 * 0.01, "triangles {tri}");
    assert!(r.get("verdict").is_none(), "a healthy house has no verdict: {}", r["verdict"]);
    assert_eq!(r["failures_by_reason"].as_object().unwrap().len(), 0);

    let lo: Vec<f64> = r["bbox_m"]["min"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let hi: Vec<f64> = r["bbox_m"]["max"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let (want_lo, want_hi) = ([-3.0, -3.0, -1.0], [15.0, 13.0, 6.32]);
    for k in 0..3 {
        assert!((lo[k] - want_lo[k]).abs() < 0.05, "min[{k}] = {}", lo[k]);
        assert!((hi[k] - want_hi[k]).abs() < 0.05, "max[{k}] = {}", hi[k]);
    }
    assert_eq!(r["products"].as_array().unwrap().len(), 121, "full list by default");

    // detail=problems keeps only what needs a look: nothing here.
    let p = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
    assert_eq!(p["products"].as_array().unwrap().len(), 0);
    assert_eq!(p["totals"], r["totals"]);
    cb_close(id);
}

/// FZK with every extrusion pointing along the profile plane: the geometry
/// kernel refuses those products, the rest of the file stays valid.
fn broken_fzk() -> PathBuf {
    let mut text = std::fs::read_to_string(fzk()).unwrap();
    assert!(text.is_ascii(), "the mutation works on text");
    let (new_id, mut out, mut rest, mut n) = (9_999_990u32, String::new(), text.as_str(), 0);
    let key = "IFCEXTRUDEDAREASOLID(";
    while let Some(at) = rest.find(key) {
        let args_at = at + key.len();
        let end = rest[args_at..].find(')').expect("closing parenthesis") + args_at;
        let mut args: Vec<&str> = rest[args_at..end].split(',').collect();
        assert!(args.len() == 4, "unexpected extrusion arguments: {args:?}");
        let replacement = format!("#{new_id}");
        args[2] = &replacement;
        out.push_str(&rest[..args_at]);
        out.push_str(&args.join(","));
        rest = &rest[end..];
        n += 1;
    }
    out.push_str(rest);
    assert_eq!(n, 51, "FZK has 51 extrusions");
    text = out;
    let at = text.rfind("ENDSEC;").expect("ENDSEC");
    text.insert_str(at, &format!("#{new_id}=IFCDIRECTION((1.,0.,0.));\r\n"));
    let path = scratch("fzk_broken.ifc");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn broken_model_gets_a_verdict_with_guids_and_grouped_reasons() {
    let id = open(&broken_fzk());
    let r = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
    assert_eq!(r["verdict"], "model_broken");
    let failed = r["totals"]["failed"].as_u64().unwrap();
    let okc = r["totals"]["ok"].as_u64().unwrap();
    assert!(failed > 0 && (failed as f64) / ((failed + okc) as f64) > 0.05, "{}", r["totals"]);

    let groups = r["failures_by_reason"].as_object().unwrap();
    assert_eq!(groups.len(), 1, "one cause, one group: {groups:?}");
    let (reason, count) = groups.iter().next().unwrap();
    assert!(reason.contains("extrusion direction in the profile plane"), "{reason}");
    assert_eq!(count.as_u64().unwrap(), failed);

    let products = r["products"].as_array().unwrap();
    assert_eq!(products.len() as u64, failed, "problems lists only failures");
    for p in products {
        assert_eq!(p["status"], "failed");
        assert_eq!(p["guid"].as_str().map(str::len), Some(22), "every failure carries its GlobalId: {p}");
        assert!(p["class"].as_str().unwrap().starts_with("Ifc"));
        assert!(p["reason"].as_str().unwrap().contains("profile plane"));
    }
    // The failed product can be looked up with `get` by that very GUID.
    let guid = products[0]["guid"].as_str().unwrap();
    let got = ok(id, &format!(r#"{{"op":"get","guid":"{guid}"}}"#));
    assert_eq!(got["guid"], guid);
    cb_close(id);
}

#[test]
fn tiny_or_odd_fixtures_get_the_documented_verdicts() {
    let dir = data_dir().join("mep_ifc");

    // One of three products fails -> over the 5 % line (spec 6.4, taken literally).
    let id = open(&dir.join("1269--Project_IfcDuctFitting.ifc"));
    let r = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
    assert_eq!(r["verdict"], "model_broken");
    assert_eq!(r["totals"]["failed"], 1);
    assert_eq!(r["totals"]["ok"], 2);
    cb_close(id);

    // Model in inches, 0.6 x 0.6 x 0.7 m in total -> "suspect_units" (spec 6.4).
    let id = open(&dir.join("building_service_element_air-terminal.ifc"));
    let info = ok(id, r#"{"op":"info"}"#);
    assert_eq!(info["length_unit"]["name"], "inch");
    assert_eq!(info["length_unit"]["to_metre"], 0.0254);
    let r = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
    assert_eq!(r["verdict"], "suspect_units");
    assert_eq!(r["totals"]["failed"], 0);
    cb_close(id);

    // A normal building in millimetres: unit conversion is applied, no verdict.
    let id = open(&dir.join("Building-Architecture.ifc"));
    let info = ok(id, r#"{"op":"info"}"#);
    assert_eq!(info["length_unit"]["to_metre"], 0.001);
    let r = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
    assert!(r.get("verdict").is_none(), "{}", r["verdict"]);
    assert_eq!(r["totals"]["ok"], 14);
    assert_eq!(r["totals"]["triangles"], 1170);
    cb_close(id);
}

#[test]
fn large_ifc2x3_models_open_and_mesh_without_a_verdict() {
    // (file, schema, products, failed, triangles) - the numbers the IFC spike
    // measured with the same library version.
    let cases = [
        ("Clinic_HVAC.ifc", "IFC2X3", 3_967u64, 1u64, 538_954u64),
        ("Duplex_MEP_20110907.ifc", "IFC2X3", 968, 0, 337_130),
        ("Duplex_Plumbing_20121113.ifc", "IFC2X3", 499, 0, 334_682),
    ];
    for (name, schema, products, failed, triangles) in cases {
        let id = open(&data_dir().join("mep_ifc").join(name));
        let info = ok(id, r#"{"op":"info"}"#);
        assert_eq!(info["schema"], schema, "{name}");
        assert!(info["entities"].as_u64().unwrap() > 100_000, "{name}");
        let r = ok(id, r#"{"op":"mesh_report","detail":"problems"}"#);
        assert_eq!(r["totals"]["products"], products, "{name}");
        assert_eq!(r["totals"]["failed"], failed, "{name}");
        assert_eq!(r["totals"]["triangles"], triangles, "{name}");
        assert!(r.get("verdict").is_none(), "{name}: {}", r["verdict"]);
        assert_eq!(r["products"].as_array().unwrap().len() as u64, failed, "{name}");
        // The numbers of the report and of the scene are the same story.
        let scene = ok(id, r#"{"op":"scene"}"#);
        assert_eq!(scene["elements"].as_array().unwrap().len() as u64, products, "{name}");
        cb_close(id);
    }
}

// -------------------------------------------------------------- save, scene

#[test]
fn save_then_reopen_keeps_every_class_and_every_guid() {
    let a = open(&fzk());
    let out = scratch("fzk_saved.ifc");
    let s = ok(a, &format!(r#"{{"op":"save","path":{}}}"#, Value::String(out.to_str().unwrap().into())));
    assert_eq!(s["entities_before"], s["entities_after"]);
    assert_eq!(s["lost"].as_array().unwrap().len(), 0, "{}", s["lost"]);
    assert!(out.metadata().unwrap().len() > 1_000_000);

    let b = open(&out);
    assert_eq!(take(cb_source_format(b)), "ifc");
    let (ia, ib) = (ok(a, r#"{"op":"info"}"#), ok(b, r#"{"op":"info"}"#));
    assert_eq!(ia["entities"], ib["entities"]);
    assert_eq!(class_map(&ia), class_map(&ib), "entity count per class");
    assert_eq!(guids_of_scene(a), guids_of_scene(b), "same GlobalIds");
    assert_eq!(guids_of_scene(a).len(), 121);
    let (ma, mb) = (ok(a, r#"{"op":"mesh_report"}"#), ok(b, r#"{"op":"mesh_report"}"#));
    assert_eq!(ma["totals"], mb["totals"], "same geometry after the round trip");
    cb_close(a);
    cb_close(b);
}

#[test]
fn save_to_an_impossible_path_is_an_io_error() {
    let id = open(&fzk());
    let bad = scratch("no/such/dir/x.ifc");
    let req = format!(r#"{{"op":"save","path":{}}}"#, Value::String(bad.to_str().unwrap().into()));
    assert_eq!(code(id, &req), "io");
    cb_close(id);
}

#[test]
fn scene_lists_products_with_boxes_colours_and_storeys() {
    let id = open(&fzk());
    let s = ok(id, r#"{"op":"scene"}"#);
    assert_eq!(s["format"], "ifc");
    assert_eq!(s["units"], "m");
    assert_eq!(s["truncated"], false);
    assert_eq!(s["prims"].as_array().unwrap().len(), 0, "no 2D primitives in an IFC scene");
    assert_eq!(s["counts"]["IfcWindow"], 11);
    assert_eq!(s["counts"]["IfcDoor"], 5);
    let b = s["bounds"].as_array().unwrap();
    assert_eq!(b.len(), 6);
    let els = s["elements"].as_array().unwrap();
    assert_eq!(els.len(), 121);
    let wall = els.iter().find(|e| e["class"] == "IfcWallStandardCase").unwrap();
    assert!(wall["bbox"].as_array().unwrap().len() == 6);
    assert!(wall["storey"].is_string() || wall["storey"].is_null());
    cb_close(id);
}

// ---------------------------------------------------------------------- GLB

fn read_u32s(bin: &[u8], off: usize, n: usize) -> Vec<u32> {
    (0..n)
        .map(|i| u32::from_le_bytes(bin[off + 4 * i..off + 4 * i + 4].try_into().unwrap()))
        .collect()
}

#[test]
fn glb_has_one_valid_node_per_meshed_product() {
    let id = open(&fzk());
    let summary = ok(id, r#"{"op":"glb"}"#);
    assert_eq!(summary["nodes"], 107);
    assert_eq!(summary["skipped"], 0);

    let bytes = bytes_of(id, r#"{"op":"glb"}"#);
    assert_eq!(bytes.len() as u64, summary["bytes"].as_u64().unwrap());
    let (doc, bin) = cadbridge::glb::parse_glb(&bytes).expect("a well-formed GLB");

    assert_eq!(doc["asset"]["version"], "2.0");
    assert_eq!(doc["asset"]["extras"]["up"], "y");
    let nodes = doc["nodes"].as_array().unwrap();
    let product_nodes: Vec<&Value> = nodes.iter().filter(|n| n.get("mesh").is_some()).collect();
    assert_eq!(product_nodes.len(), 107);
    // Y-up: one root node turns the model upright and carries every product.
    let roots = doc["scenes"][0]["nodes"].as_array().unwrap();
    assert_eq!(roots.len(), 1);
    let root = &nodes[roots[0].as_u64().unwrap() as usize];
    assert_eq!(root["children"].as_array().unwrap().len(), 107);
    assert!(root["rotation"].is_array());

    let guids = guids_of_scene(id);
    let accessors = doc["accessors"].as_array().unwrap();
    let views = doc["bufferViews"].as_array().unwrap();
    assert_eq!(doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin.len());
    let mut triangles = 0usize;
    for n in &product_nodes {
        let name = n["name"].as_str().unwrap();
        assert!(guids.contains(name), "node name {name} is a GlobalId from the model");
        assert_eq!(n["extras"]["id"].as_u64().is_some(), true);
        assert!(n["extras"]["class"].as_str().unwrap().starts_with("Ifc"));
        assert_eq!(n["matrix"].as_array().unwrap().len(), 16);

        let prim = &doc["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let pos = &accessors[prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let idx = &accessors[prim["indices"].as_u64().unwrap() as usize];
        assert_eq!(pos["componentType"], 5126);
        assert_eq!(idx["componentType"], 5125);
        let (vcount, icount) = (pos["count"].as_u64().unwrap() as usize, idx["count"].as_u64().unwrap() as usize);
        assert!(vcount > 0 && icount > 0 && icount % 3 == 0);
        let view = &views[idx["bufferView"].as_u64().unwrap() as usize];
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        assert!(off + 4 * icount <= bin.len());
        assert!(read_u32s(&bin, off, icount).iter().all(|&i| (i as usize) < vcount), "{name}: index out of range");
        assert_eq!(pos["min"].as_array().unwrap().len(), 3);
        assert_eq!(pos["max"].as_array().unwrap().len(), 3);
        triangles += icount / 3;
        let mat = &doc["materials"][prim["material"].as_u64().unwrap() as usize];
        assert_eq!(mat["doubleSided"], true);
    }
    assert!((triangles as f64 - 22_272.0).abs() <= 222.0, "triangles in the GLB: {triangles}");
    cb_close(id);
}

#[test]
fn glb_options_subset_of_guids_and_z_up() {
    let id = open(&fzk());
    let found = ok(id, r#"{"op":"find","selector":"IfcWindow"}"#);
    let windows: Vec<String> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["guid"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(windows.len(), 11);
    let pick = &windows[..3];
    let req = serde_json::json!({"op": "glb", "guids": pick, "up": "z"}).to_string();
    let bytes = bytes_of(id, &req);
    let (doc, _) = cadbridge::glb::parse_glb(&bytes).expect("GLB");
    assert_eq!(doc["asset"]["extras"]["up"], "z");
    let nodes = doc["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "no root node when the axes stay IFC");
    let mut names: Vec<&str> = nodes.iter().map(|n| n["name"].as_str().unwrap()).collect();
    names.sort();
    let mut want: Vec<&str> = pick.iter().map(String::as_str).collect();
    want.sort();
    assert_eq!(names, want);

    // An unknown GUID in the list is an error, not a silently smaller file.
    let bad = serde_json::json!({"op": "glb", "guids": ["0000000000000000000000"]}).to_string();
    assert_eq!(code(id, &bad), "not_found");
    assert!(bytes_of(id, &bad).is_empty(), "failure through cb_call_bytes is an empty buffer");
    cb_close(id);
}

// -------------------------------------------------- the two worlds are apart

#[test]
fn drawing_operations_on_an_ifc_session_are_refused_cleanly() {
    let id = open(&fzk());
    assert_eq!(code(id, r#"{"op":"blocks"}"#), "not_supported_for_format");
    assert_eq!(code(id, r#"{"op":"linetypes"}"#), "not_supported_for_format");
    let raw = take(cb_extract_texts(id));
    assert_eq!(raw, "ERR:not a drawing");
    let out = scratch("never_written.dxf");
    let raw = take(cb_save_dxf(id, c(out.to_str().unwrap()).as_ptr()));
    assert_eq!(raw, "ERR:not a drawing");
    assert!(!out.exists());
    cb_close(id);
}

#[test]
fn ifc_operations_on_a_drawing_session_are_refused_cleanly() {
    use acadrust::document::CadDocument;
    use acadrust::entities::{EntityType, Line};
    use acadrust::io::dxf::DxfWriter;

    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 5.0, 0.0, 0.0))).unwrap();
    let path = scratch("plain.dxf");
    DxfWriter::new(&doc).write_to_file(&path).unwrap();

    let id = open(&path);
    assert_eq!(take(cb_source_format(id)), "dxf");
    for op in ["tree", "find", "validate", "mesh_report", "glb"] {
        let req = format!(r#"{{"op":"{op}"}}"#);
        assert_eq!(code(id, &req), "not_supported_for_format", "{op}");
    }
    assert!(bytes_of(id, r#"{"op":"glb"}"#).is_empty());
    // Phase 6A: `get` reads one entity of a drawing by handle (without one it is a bad request, not "unsupported").
    assert_eq!(code(id, r#"{"op":"get"}"#), "bad_args");
    // Phase 5: `info`, `bbox` and `units_report` read drawings too; `save_as_*` is for drawings only.
    assert_eq!(ok(id, r#"{"op":"info"}"#)["format"], "drawing");
    assert_eq!(ok(id, r#"{"op":"bbox"}"#)["count"], 1);
    assert!(ok(id, r#"{"op":"units_report"}"#)["verdict"].is_string());
    // The drawing itself is untouched by all this.
    assert_eq!(ok(id, r#"{"op":"scene"}"#)["prims"].as_array().unwrap().len(), 1);
    cb_close(id);
}

#[test]
fn closing_a_session_forgets_it() {
    let id = open(&fzk());
    cb_close(id);
    assert_eq!(code(id, r#"{"op":"info"}"#), "no_session");
    assert!(bytes_of(id, r#"{"op":"glb"}"#).is_empty());
}
