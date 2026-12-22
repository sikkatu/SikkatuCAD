// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C14: walls that join, layers and the line they are drawn on, rooms from walls, the numbers of an element,
// and the codes of model_check that need them. The models are built through the API.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-walls-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    guard
}

fn ask(req: &Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

fn refused(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_ne!(s, 200, "{req} -> {v}");
    v
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: new validation errors: {d}");
    d
}

fn model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Walls","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap()
}

fn wall(s: u64, a: [f64; 2], b: [f64; 2], t: f64) -> String {
    edit(s, "add_wall", None, json!({"start":a,"end":b,"thickness":t,"height":3.0}))["guid"].as_str().unwrap().to_string()
}

fn ring(s: u64) -> Vec<String> {
    vec![
        wall(s, [0.0, 0.0], [6.0, 0.0], 0.2),
        wall(s, [6.0, 0.0], [6.0, 4.0], 0.2),
        wall(s, [6.0, 4.0], [0.0, 4.0], 0.2),
        wall(s, [0.0, 4.0], [0.0, 0.0], 0.2),
    ]
}

fn report(s: u64, g: &str) -> Value {
    ok(json!({"op":"quick_report","session":s,"guid":g}))
}

fn detect(s: u64) -> Value {
    ok(json!({"op":"spaces_detect","session":s,"storey":"Level 1"}))
}

fn attr_of(s: u64, g: &str, name: &str) -> Value {
    let got = ok(json!({"op":"get","session":s,"guid":g}));
    got["attributes"].as_array().unwrap().iter().find(|a| a["name"] == name).map(|a| a["value"].clone()).unwrap_or(Value::Null)
}

fn count(s: u64, sel: &str) -> u64 {
    ok(json!({"op":"find","session":s,"selector":sel}))["total"].as_u64().unwrap()
}

fn first_guid(s: u64, sel: &str) -> String {
    ok(json!({"op":"find","session":s,"selector":sel}))["items"][0]["guid"].as_str().unwrap().to_string()
}

fn area_sorted(d: &Value) -> Vec<f64> {
    let mut a: Vec<f64> = d["rooms"].as_array().unwrap().iter().map(|r| r["area"].as_f64().unwrap()).collect();
    a.sort_by(|x, y| x.total_cmp(y));
    a
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn walls_join_into_a_ring_and_bound_one_room() {
    let _g = setup();
    let s = model();
    let w = ring(s);
    // the joins: four corners
    assert_eq!(count(s, "IfcRelConnectsPathElements"), 4);
    let d = detect(s);
    assert_eq!(d["total"], 1, "{d}");
    let r = &d["rooms"][0];
    assert!(near(r["area"].as_f64().unwrap(), 5.8 * 3.8, 1e-3), "{r}");
    assert!(near(r["perimeter"].as_f64().unwrap(), 2.0 * (5.8 + 3.8), 1e-3), "{r}");
    assert_eq!(r["height"], 3.0, "no slab: the height of the walls");
    assert_eq!(r["walls"].as_array().unwrap().len(), 4);
    // a mitred corner: the side of the first wall is as long as the outside
    let q = report(s, &w[0]);
    assert_eq!(q["kind"], "wall");
    assert_eq!(q["length"], 6.0);
    assert_eq!(q["thickness"], 0.2);
    assert!(near(q["volume"].as_f64().unwrap(), 6.0 * 0.2 * 3.0, 1e-6), "{q}: mitres take as much as they add");
}

#[test]
fn an_end_near_another_wall_goes_onto_it_and_a_tee_stops_at_the_face() {
    let _g = setup();
    let s = model();
    ring(s);
    // 5 cm short of the bottom wall's axis, 3 cm past the top one
    let p = edit(s, "add_wall", None, json!({"start":[3.0, 0.05],"end":[3.0, 4.03],"thickness":0.1,"height":3.0}));
    let g = p["guid"].as_str().unwrap().to_string();
    let q = report(s, &g);
    assert!(near(q["length"].as_f64().unwrap(), 4.0, 1e-6), "the ends went onto the axes: {q}");
    // the body stops at the faces: 4.0 - 0.2
    assert!(near(q["volume"].as_f64().unwrap(), 3.8 * 0.1 * 3.0, 1e-6), "{q}");
    let d = detect(s);
    assert_eq!(area_sorted(&d), vec![10.83, 10.83], "{d}");
}

#[test]
fn rooms_follow_the_walls_and_keep_their_ids_and_names() {
    let _g = setup();
    let s = model();
    let w = ring(s);
    let made = edit(s, "add_spaces", None, json!({"storey":"Level 1","lang":"ru"}));
    let first = made["spaces"][0].as_str().unwrap().to_string();
    assert_eq!(attr_of(s, &first, "LongName"), "Помещение 1");
    // a partition splits it: the larger half keeps the id and the name, the other is new
    let p = edit(s, "add_wall", None, json!({"start":[2.0, 0.0],"end":[2.0, 4.0],"thickness":0.1,"height":3.0}));
    assert_eq!(p["spaces_updated"], 2, "{p}");
    assert_eq!(count(s, "IfcSpace"), 2);
    assert_eq!(attr_of(s, &first, "LongName"), "Помещение 1");
    // moving the partition keeps both
    let pg = p["guid"].as_str().unwrap().to_string();
    let moved = edit(s, "move", Some(&pg), json!({"dx":0.5}));
    assert!(moved["merged"].is_null(), "{moved}");
    assert_eq!(count(s, "IfcSpace"), 2);
    assert_eq!(attr_of(s, &first, "LongName"), "Помещение 1");
    // deleting it merges them back into the larger one, named
    let gone = edit(s, "delete", Some(&pg), json!({}));
    assert_eq!(gone["merged"].as_array().map(|a| a.len()), Some(1), "{gone}");
    assert_eq!(count(s, "IfcSpace"), 1);
    let _ = w;
}

#[test]
fn spaces_of_another_program_are_left_alone_unless_adopted() {
    let _g = setup();
    let s = model();
    ring(s);
    edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    // make the space look foreign: drop its SKT_Auto
    let sp = first_guid(s, "IfcSpace");
    edit(s, "set_prop", Some(&sp), json!({"pset":"SKT_Auto","name":"Source","value":"other"}));
    let r = refused(json!({"op":"edit","session":s,"action":"add_spaces","params":{"storey":"Level 1"}}));
    assert_eq!(r["error"]["reason"], "spaces_exist", "{r}");
    let a = edit(s, "add_spaces", None, json!({"storey":"Level 1","adopt":true}));
    assert_eq!(a["spaces"][0], sp, "adopted with its GlobalId: {a}");
}

#[test]
fn layers_justify_and_wall_types() {
    let _g = setup();
    let s = model();
    let p = edit(s, "add_wall", None, json!({"start":[0.0,0.0],"end":[4.0,0.0],"height":3.0,"type":"block_insulated","justify":"left"}));
    let g = p["guid"].as_str().unwrap().to_string();
    let q = report(s, &g);
    assert!(near(q["thickness"].as_f64().unwrap(), 0.28, 1e-9), "{q}");
    assert_eq!(q["layers"].as_array().unwrap().len(), 4);
    assert_eq!(q["layers"][2]["material"], "Concrete block");
    assert_eq!(q["justify"], "left");
    // the line is the left face: the body lies right of it (y from -0.28 to 0)
    let b = ok(json!({"op":"bbox","session":s,"guid":g}));
    let c = b["center"][1].as_f64().unwrap();
    assert!(near(c, -0.14, 1e-4) && near(b["size"][1].as_f64().unwrap(), 0.28, 1e-4), "{b}");
    let unknown = refused(json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[1,0],"height":3,"type":"cardboard"}}));
    assert_eq!(unknown["error"]["reason"], "wall_type_unknown", "{unknown}");
    // the layers check: silent now
    let c = ok(json!({"op":"model_check","session":s,"codes":["wall_layers_mismatch"]}));
    assert_eq!(c["counts"]["wall_layers_mismatch"], Value::Null, "{c}");
}

#[test]
fn split_wall_cuts_and_refuses_through_an_opening() {
    let _g = setup();
    let s = model();
    let g = wall(s, [0.0, 0.0], [6.0, 0.0], 0.2);
    edit(s, "add_door", Some(&g), json!({"at":4.0,"width":0.9,"height":2.1}));
    let r = refused(json!({"op":"edit","session":s,"action":"split_wall","target":g,"params":{"at":4.2}}));
    assert_eq!(r["error"]["reason"], "opening_at_split", "{r}");
    let d = edit(s, "split_wall", Some(&g), json!({"at":2.0}));
    assert_eq!(d["lengths"], json!([2.0, 4.0]), "{d}");
    assert_eq!(d["openings_moved"], 1);
    let second = d["guid"].as_str().unwrap().to_string();
    assert_eq!(report(s, &second)["openings"], 1);
    assert_eq!(report(s, &g)["openings"], 0);
    // the halves meet end to end
    assert_eq!(count(s, "IfcRelConnectsPathElements"), 1);
}

#[test]
fn a_boundary_without_a_wall_divides_rooms() {
    let _g = setup();
    let s = model();
    ring(s);
    edit(s, "add_boundary", None, json!({"start":[3.0,0.0],"end":[3.0,4.0]}));
    let d = detect(s);
    assert_eq!(d["total"], 2, "{d}");
    // no thickness: the two halves make the whole inside
    let sum: f64 = area_sorted(&d).iter().sum();
    assert!(near(sum, 5.8 * 3.8, 1e-3), "{d}");
}

#[test]
fn quick_report_of_a_slab_and_a_run() {
    let _g = setup();
    let s = model();
    let slab = edit(s, "add_slab", None, json!({"points":[[0,0],[5,0],[5,4],[0,4]],"thickness":0.2}));
    let q = report(s, slab["guid"].as_str().unwrap());
    assert_eq!(q["kind"], "slab");
    assert!(near(q["area"].as_f64().unwrap(), 20.0, 1e-6) && near(q["thickness"].as_f64().unwrap(), 0.2, 1e-6) && near(q["perimeter"].as_f64().unwrap(), 18.0, 1e-6), "{q}");
}

#[test]
fn room_codes_fire_and_fall_silent() {
    let _g = setup();
    let s = model();
    let w = ring(s);
    let p = edit(s, "add_wall", None, json!({"start":[3.0,0.0],"end":[3.0,4.0],"thickness":0.1,"height":3.0}));
    let pg = p["guid"].as_str().unwrap().to_string();
    let codes = json!(["no_entrance","space_unreachable","space_no_slab","door_blocked"]);
    let c = ok(json!({"op":"model_check","session":s,"codes":codes}));
    assert_eq!(c["counts"]["no_entrance"], 1, "{c}");
    // an entrance into the left room: the right one cannot be reached
    edit(s, "add_door", Some(&w[0]), json!({"at":1.0,"width":0.9,"height":2.1}));
    let c = ok(json!({"op":"model_check","session":s,"codes":codes}));
    assert_eq!(c["counts"]["no_entrance"], Value::Null, "{c}");
    assert_eq!(c["counts"]["space_unreachable"], 1, "{c}");
    let f = &c["findings"][0];
    assert_eq!(f["message"], f["msg"]);
    assert_eq!(f["ids"], f["guids"]);
    // a door in the partition
    edit(s, "add_door", Some(&pg), json!({"at":2.0,"width":0.8,"height":2.1}));
    let c = ok(json!({"op":"model_check","session":s,"codes":codes}));
    assert_eq!(c["counts"]["space_unreachable"], Value::Null, "{c}");
    // rooms without a slab under them: a model without any slab (of the networks alone) is not judged
    edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    let c = ok(json!({"op":"model_check","session":s,"codes":["space_no_slab"]}));
    assert_eq!(c["counts"]["space_no_slab"], Value::Null, "{c}");
    // a slab under the left room only: the right one has none
    edit(s, "add_slab", None, json!({"points":[[-0.1,-0.1],[3.0,-0.1],[3.0,4.1],[-0.1,4.1]],"thickness":0.2,"z":-0.2}));
    let c = ok(json!({"op":"model_check","session":s,"codes":["space_no_slab"]}));
    assert_eq!(c["counts"]["space_no_slab"], 1, "{c}");
    edit(s, "add_slab", None, json!({"points":[[-0.1,-0.1],[6.1,-0.1],[6.1,4.1],[-0.1,4.1]],"thickness":0.2,"z":-0.2}));
    let c = ok(json!({"op":"model_check","session":s,"codes":["space_no_slab"]}));
    assert_eq!(c["counts"]["space_no_slab"], Value::Null, "{c}");
}

#[test]
fn the_palette_offers_materials_and_wall_types_in_the_language_asked() {
    let _g = setup();
    let p = ok(json!({"op":"palette","lang":"ru"}));
    let types = p["wall_types"].as_array().unwrap();
    let panel = types.iter().find(|t| t["id"] == "precast_panel").unwrap();
    assert_eq!(panel["name"], "Сборная ЖБ панель");
    assert_eq!(panel["thickness"], 0.16);
    assert_eq!(panel["layers"][0]["name"], "Сборный железобетон");
    let gap = p["materials"].as_array().unwrap().iter().find(|m| m["id"] == "air_gap").unwrap();
    assert_eq!(gap["ventilated"], true);
    assert_eq!(gap["name"], "Вентилируемый зазор");
}

/// С31: Spanish (of Mexico) names of the palette, of a new wall and of the rooms found from walls.
#[test]
fn the_palette_and_a_new_wall_speak_spanish() {
    let _g = setup();
    let p = ok(json!({"op":"palette","lang":"es"}));
    let panel = p["wall_types"].as_array().unwrap().iter().find(|t| t["id"] == "precast_panel").unwrap();
    assert_eq!(panel["name"], "Panel de concreto prefabricado");
    assert_eq!(panel["layers"][0]["name"], "Concreto prefabricado");
    let s = model();
    let d = edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"height":3.0,"lang":"es","layers":[
        {"material":"aac_block","thickness":0.2},
        {"material":"cement_plaster","thickness":0.02}]}));
    let q = report(s, d["guid"].as_str().unwrap());
    assert_eq!(q["layers"][0]["material"], "Block de concreto celular", "{q}");
    assert_eq!(q["layers"][1]["material"], "Aplanado de cemento", "{q}");
    // the rooms found from walls are "Espacio 1", "Espacio 2" ...
    let s = model();
    ring(s);
    let made = edit(s, "add_spaces", None, json!({"storey":"Level 1","lang":"es"}));
    let first = made["spaces"][0].as_str().unwrap().to_string();
    assert_eq!(attr_of(s, &first, "LongName"), "Espacio 1");
}

#[test]
fn layers_in_millimetres_of_any_material_and_a_ventilated_gap() {
    let _g = setup();
    let s = model();
    // a facade the palette does not have: own words for the cladding, ids for the rest
    let d = edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"height":3.0,"lang":"ru","layers":[
        {"material":"Сайдинг из лиственницы","thickness":0.02},
        {"material":"air_gap","thickness":0.03},
        {"material":"mineral_wool","thickness":0.12},
        {"material":"precast_concrete","thickness":0.14}]}));
    let g = d["guid"].as_str().unwrap().to_string();
    let q = report(s, &g);
    assert!(near(q["thickness"].as_f64().unwrap(), 0.31, 1e-9), "{q}");
    assert_eq!(q["layers"][0]["material"], "Сайдинг из лиственницы");
    assert_eq!(q["layers"][1]["material"], "Вентилируемый зазор");
    assert_eq!(q["layers"][1]["ventilated"], true);
    assert_eq!(q["layers"][3]["material"], "Сборный железобетон");
}

#[test]
fn set_wall_layers_changes_a_drawn_wall_with_its_joins_and_openings() {
    let _g = setup();
    let s = model();
    let w = ring(s);
    // a pipe through the first wall and its opening
    let run = edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,-1.0,1.0],[2.0,1.0,1.0]],"profile":{"circle":0.05}}));
    assert_eq!(run["segments"], 1, "{run}");
    edit(s, "add_penetrations", None, json!({}));
    assert_eq!(ok(json!({"op":"penetration_table","session":s}))["rows"][0]["depth_mm"], 200);
    // the first wall gets a build-up of 300 mm: its body and the corners follow, the opening goes through it
    let d = edit(s, "set_wall_layers", Some(&w[0]), json!({"type":"aac_block","lang":"en"}));
    assert!(near(d["thickness"].as_f64().unwrap(), 0.23, 1e-9), "{d}");
    assert_eq!(d["penetrations_remade"], 1, "{d}");
    let q = report(s, &w[0]);
    assert_eq!(q["layers"].as_array().unwrap().len(), 3);
    assert!(near(q["volume_gross"].as_f64().unwrap(), 6.0 * 0.23 * 3.0, 1e-6), "the mitres of a thicker wall: {q}");
    assert!(q["volume"].as_f64().unwrap() < q["volume_gross"].as_f64().unwrap(), "less the opening of the pipe: {q}");
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["rows"][0]["depth_mm"], 230, "{t}");
    // back to one thickness without layers
    edit(s, "set_wall_layers", Some(&w[0]), json!({"thickness":0.2}));
    let q = report(s, &w[0]);
    assert!(q["layers"].is_null(), "{q}");
    assert_eq!(q["thickness"], 0.2);
    // nothing to set
    let r = refused(json!({"op":"edit","session":s,"action":"set_wall_layers","target":w[1],"params":{}}));
    assert_eq!(r["error"]["code"], "bad_args", "{r}");
}

#[test]
fn wall_types_of_ones_own_come_from_a_palette_file() {
    let (_g, dir) = (setup(), DIR.get().unwrap().clone());
    let file = dir.join("my_walls.json");
    std::fs::write(&file, json!({"version":1,"categories":[],"wall_types":[
        {"id":"my_panel_180","name":"Панель 180 + EPS 80","layers":[{"material":"eps","thickness":0.08},{"material":"precast_concrete","thickness":0.18}]}
    ]}).to_string()).unwrap();
    let a = ok(json!({"op":"palette_add","file":"my_walls.json"}));
    assert_eq!(a["wall_types"], 1, "{a}");
    let p = ok(json!({"op":"palette","lang":"ru"}));
    let mine = p["wall_types"].as_array().unwrap().iter().find(|t| t["id"] == "my_panel_180").cloned().unwrap();
    assert_eq!(mine["user"], true);
    assert!(near(mine["thickness"].as_f64().unwrap(), 0.26, 1e-9), "{mine}");
    let s = model();
    let d = edit(s, "add_wall", None, json!({"start":[0,0],"end":[3,0],"height":3.0,"type":"my_panel_180","lang":"ru"}));
    let q = report(s, d["guid"].as_str().unwrap());
    assert_eq!(q["layers"][0]["material"], "Пенополистирол (EPS)");
    // a broken type is refused with what is wrong
    std::fs::write(&file, json!({"categories":[],"wall_types":[{"id":"x","name":"X","layers":[{"material":"eps","thickness":-1}]}]}).to_string()).unwrap();
    let r = refused(json!({"op":"palette_add","file":"my_walls.json"}));
    assert_eq!(r["error"]["reason"], "palette_bad_file", "{r}");
}

/// The time of rooms on a storey of 220 walls (a grid of 10 × 10 rooms of 3 × 3 m): `cargo test --release --test
/// ifc_walls -- --ignored --nocapture`. The numbers go into NOTES.md.
#[test]
#[ignore]
fn timing_of_rooms_on_a_storey_of_220_walls() {
    let _g = setup();
    let s = model();
    let n = 10;
    let mut edits = Vec::new();
    for i in 0..=n {
        for j in 0..n {
            let (a, b) = (i as f64 * 3.0, j as f64 * 3.0);
            edits.push(json!({"action":"add_wall","params":{"start":[a, b],"end":[a, b + 3.0],"thickness":0.15,"height":3.0}}));
            edits.push(json!({"action":"add_wall","params":{"start":[b, a],"end":[b + 3.0, a],"thickness":0.15,"height":3.0}}));
        }
    }
    let t = std::time::Instant::now();
    let d = ok(json!({"op":"edit_batch","session":s,"edits":edits,"validate":false}));
    let build = t.elapsed();
    assert_eq!(d["applied"], 220, "{d}");
    let t = std::time::Instant::now();
    let r = detect(s);
    let det = t.elapsed();
    assert_eq!(r["total"], 100, "{}", r["total"]);
    let t = std::time::Instant::now();
    edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    let add = t.elapsed();
    let t = std::time::Instant::now();
    let w = ok(json!({"op":"find","session":s,"selector":"IfcWall"}))["items"][0]["guid"].as_str().unwrap().to_string();
    edit(s, "move", Some(&w), json!({"dx":0.3}));
    let mv = t.elapsed();
    println!("220 walls: build {build:?} (joins after each wall), spaces_detect {det:?}, add_spaces {add:?}, move one wall with joins and 100 rooms {mv:?}");
}

#[test]
fn a_slab_a_floor_and_a_ceiling_by_a_room_follow_its_walls() {
    let _g = setup();
    let s = model();
    let w = ring(s);
    let made = edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    let room = made["spaces"][0].as_str().unwrap().to_string();
    // inner: the room itself, 5.8 x 3.8; axes: 6 x 4; outer: 6.2 x 4.2
    let area = |g: &str| report(s, g)["area"].as_f64().unwrap();
    let inner = edit(s, "add_slab", None, json!({"space":room,"thickness":0.2}));
    let axes = edit(s, "add_slab", None, json!({"space":room,"thickness":0.2,"outline":"axes"}));
    let outer = edit(s, "add_slab", None, json!({"space":room,"thickness":0.2,"outline":"outer","at":"ceiling"}));
    let (gi, ga, go) = (inner["guid"].as_str().unwrap().to_string(), axes["guid"].as_str().unwrap().to_string(), outer["guid"].as_str().unwrap().to_string());
    assert!(near(area(&gi), 5.8 * 3.8, 1e-3), "{}", area(&gi));
    assert!(near(area(&ga), 6.0 * 4.0, 1e-3), "{}", area(&ga));
    assert!(near(area(&go), 6.2 * 4.2, 1e-3), "{}", area(&go));
    let floor = edit(s, "add_covering", None, json!({"space":room,"kind":"FLOORING"}));
    assert_eq!(floor["class"], "IfcCovering");
    let ceiling = edit(s, "add_covering", None, json!({"space":room,"kind":"CEILING"}));
    assert_eq!(ceiling["kind"], "CEILING");
    // the right wall goes 1 m out: the room grows, the slab by it too
    let mv = edit(s, "move", Some(&w[1]), json!({"dx":1.0,"drag_joined":true}));
    assert!(mv["room_parts_redrawn"].as_array().map(|a| a.len()).unwrap_or(0) >= 3, "{mv}");
    assert!(near(area(&gi), 6.8 * 3.8, 1e-3), "{}", area(&gi));
    assert!(near(area(&ga), 7.0 * 4.0, 1e-3), "{}", area(&ga));
}

#[test]
fn a_storey_is_copied_above_with_its_elements_and_rooms() {
    let _g = setup();
    let s = ok(json!({"op":"new_ifc","name":"Two","storeys":[{"name":"Level 1","elevation":0.0},{"name":"Roof","elevation":3.0}]}))["session"].as_u64().unwrap();
    let w = ring(s);
    edit(s, "add_door", Some(&w[0]), json!({"at":2.0,"width":0.9,"height":2.1}));
    edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    let a = edit(s, "add_run", None, json!({"preset":"run_cold_water","path":[[1,1,0.5],[3,1,0.5],[3,3,0.5]],"profile":{"circle":0.025}}));
    let storeys = ok(json!({"op":"storeys","session":s}));
    let l1 = storeys["storeys"].as_array().unwrap().iter().find(|x| x["name"] == "Level 1").unwrap()["guid"].as_str().unwrap().to_string();
    let walls_before = count(s, "IfcWall");
    let d = edit(s, "duplicate_storey", Some(&l1), json!({"shift_above":true}));
    assert!((d["elevation"].as_f64().unwrap() - 3.0).abs() < 1e-9, "{d}");
    assert_eq!(count(s, "IfcWall"), walls_before * 2);
    assert_eq!(count(s, "IfcDoor"), 2);
    assert_eq!(count(s, "IfcSpace"), 2, "the rooms of the copy are found again");
    assert_eq!(d["connections"], 2, "the run's two bends join the copied pieces again: {d}");
    // the roof went up by the storey's height
    let st = ok(json!({"op":"storeys","session":s}));
    let roof = st["storeys"].as_array().unwrap().iter().find(|x| x["name"] == "Roof").unwrap().clone();
    let z = roof["elevation"].as_f64().or_else(|| roof["z"].as_f64()).unwrap();
    assert!((z - 6.0).abs() < 1e-6, "{st}");
    let _ = a;
}

#[test]
fn the_layers_of_walls_come_as_bands_for_the_screen() {
    let _g = setup();
    let s = model();
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[6,0],"height":3.0,"type":"precast_insulated"}))["guid"].as_str().unwrap().to_string();
    edit(s, "add_wall", None, json!({"start":[0,3],"end":[6,3],"height":3.0,"thickness":0.2}));
    let b = ok(json!({"op":"section_bands","session":s}));
    assert_eq!(b["total"], 1, "a wall of one layer has no bands: {b}");
    let one = &b["bands"][0];
    assert_eq!(one["guid"], json!(w));
    let edges = one["edges"].as_array().unwrap();
    let rgb = one["rgb"].as_array().unwrap();
    assert_eq!(edges.len(), rgb.len() + 1, "{b}");
    assert_eq!(rgb.len(), 3, "plaster, insulation, concrete: {b}");
    assert_eq!(rgb[1], json!([0xF2, 0xD3, 0x5B]), "the insulation is yellow: {b}");
}
