// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stages C16 and C17. Decision 11: every code of model_check is proven by a model on which it fires and the same
// model put right, on which it is silent; the models are built through the API. The openings for runs (C17): found,
// made, made again when the run moves, gone with the run, and the table of them.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-model-check-test-{}", std::process::id()));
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

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: new validation errors: {d}");
    d
}

fn model(storeys: usize) -> u64 {
    let st: Vec<Value> = (0..storeys).map(|i| json!({"name": format!("Level {}", i + 1), "elevation": 3.0 * i as f64})).collect();
    ok(json!({"op":"new_ifc","name":"Check","storeys":st}))["session"].as_u64().unwrap()
}

fn wall(s: u64, a: [f64; 2], b: [f64; 2]) -> String {
    edit(s, "add_wall", None, json!({"start":a,"end":b,"thickness":0.2,"height":3.0}))["guid"].as_str().unwrap().to_string()
}

fn check(s: u64, code: &str) -> Value {
    ok(json!({"op":"model_check","session":s,"codes":[code]}))
}

fn fires(s: u64, code: &str) -> Value {
    let c = check(s, code);
    assert!(c["counts"][code].as_u64().unwrap_or(0) >= 1, "{code} should fire: {c}");
    let f = c["findings"][0].clone();
    assert_eq!(f["code"], code);
    assert!(!f["msg"].as_str().unwrap_or("").is_empty() && f["severity"].is_string(), "{f}");
    f
}

fn silent(s: u64, code: &str) {
    let c = check(s, code);
    assert_eq!(c["counts"][code].as_u64().unwrap_or(0), 0, "{code} should be silent: {c}");
}

fn pipe(s: u64, x: f64, z: f64) -> String {
    let d = edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[x,-1.0,z],[x,1.0,z]],"profile":{"circle":0.1}}));
    d["created"].as_array().unwrap().iter().filter_map(|g| g.as_str()).find(|g| {
        let got = ok(json!({"op":"get","session":s,"guid":g}));
        got["class"] == "IfcPipeSegment"
    }).expect("a segment").to_string()
}

#[test]
fn walls_that_cross_without_a_cut() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, -2.0], [2.0, 2.0]);
    let f = fires(s, "wall_crossing");
    assert_eq!(f["guids"].as_array().unwrap().len(), 2);
    assert!((f["at"][0].as_f64().unwrap() - 2.0).abs() < 1e-3 && f["at"][1].as_f64().unwrap().abs() < 1e-3, "{f}");
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, 0.1], [2.0, 2.0]); // a T: it stops at the face
    silent(s, "wall_crossing");
}

#[test]
fn a_wall_that_stops_short_of_another() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, 0.25], [2.0, 3.0]); // 150 mm short of the face
    let f = fires(s, "wall_end_short");
    assert!(f["msg"].as_str().unwrap().contains("150"), "{f}");
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, 0.1], [2.0, 3.0]);
    silent(s, "wall_end_short");
    // a free end far from everything is no finding either
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, 1.0], [2.0, 3.0]);
    silent(s, "wall_end_short");
}

#[test]
fn a_wall_that_goes_on_with_a_small_kink() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [4.0, 0.0], [8.0, 0.2]); // 2.9 degrees, 200 mm off the line
    fires(s, "wall_nearly_aligned");
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [4.0, 0.0], [8.0, 0.0]);
    silent(s, "wall_nearly_aligned");
    // a real corner is no kink
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [4.0, 0.0], [4.0, 4.0]);
    silent(s, "wall_nearly_aligned");
}

#[test]
fn furniture_that_overlaps_and_the_same_element_twice() {
    let _g = setup();
    let s = model(1);
    edit(s, "add_preset", None, json!({"preset":"table","at":[0.0,4.0]}));
    edit(s, "add_preset", None, json!({"preset":"table","at":[0.3,4.0]}));
    fires(s, "element_overlap");
    silent(s, "duplicate_element");
    let s = model(1);
    edit(s, "add_preset", None, json!({"preset":"table","at":[0.0,4.0]}));
    edit(s, "add_preset", None, json!({"preset":"table","at":[3.0,4.0]}));
    silent(s, "element_overlap");
    let s = model(1);
    edit(s, "add_preset", None, json!({"preset":"pump","at":[1.0,1.0]}));
    edit(s, "add_preset", None, json!({"preset":"pump","at":[1.0,1.0]}));
    fires(s, "duplicate_element");
    silent(s, "element_overlap"); // a duplicate is said once, not as an overlap too
    let s = model(1);
    edit(s, "add_preset", None, json!({"preset":"pump","at":[1.0,1.0]}));
    silent(s, "duplicate_element");
}

/// Two straps of a bracing cross one another: they have one box and one kind of body, and are not the same strap twice.
#[test]
fn braces_that_cross_are_no_duplicates() {
    let _g = setup();
    let model = |second: &str| -> u64 {
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
             #1=IFCCARTESIANPOINT((0.,0.,3.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#2,$);\n\
             #4=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#5=IFCUNITASSIGNMENT((#4));\n#6=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#5);\n\
             #7=IFCLOCALPLACEMENT($,#2);\n#8=IFCBUILDINGSTOREY('0000000000000000000002',$,'Level 1',$,$,#7,$,$,.ELEMENT.,0.);\n\
             #9=IFCRELAGGREGATES('0000000000000000000003',$,$,$,#6,(#8));\n#10=IFCDIRECTION((0.,0.,1.));\n#11=IFCDIRECTION((0.8,0.6,0.));\n#12=IFCDIRECTION({second});\n\
             #13=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,0.04);\n#14=IFCLOCALPLACEMENT(#7,#2);\n#15=IFCAXIS2PLACEMENT3D(#1,#10,#11);\n#16=IFCAXIS2PLACEMENT3D(#1,#10,#12);\n\
             #17=IFCEXTRUDEDAREASOLID(#13,#15,#10,0.003);\n#18=IFCEXTRUDEDAREASOLID(#13,#16,#10,0.003);\n\
             #19=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#17));\n#20=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#18));\n\
             #24=IFCPRODUCTDEFINITIONSHAPE($,$,(#19));\n#25=IFCPRODUCTDEFINITIONSHAPE($,$,(#20));\n\
             #21=IFCMEMBER('1000000000000000000001',$,'RX1',$,$,#14,#24,$,.BRACE.);\n#22=IFCMEMBER('1000000000000000000002',$,'RX1',$,$,#14,#25,$,.BRACE.);\n\
             #23=IFCRELCONTAINEDINSPATIALSTRUCTURE('1000000000000000000003',$,$,$,(#21,#22),#8);\nENDSEC;\nEND-ISO-10303-21;\n"
        );
        let path = std::env::temp_dir().join(format!("sikkatu-braces-{}.ifc", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let s = ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap();
        let _ = std::fs::remove_file(&path);
        s
    };
    silent(model("(0.8,-0.6,0.)"), "duplicate_element");
    fires(model("(0.8,0.6,0.)"), "duplicate_element");
}

#[test]
fn a_storey_with_nothing_on_it() {
    let _g = setup();
    let s = model(2);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    let f = fires(s, "storey_empty");
    assert!(f["msg"].as_str().unwrap().contains("Level 2"), "{f}");
    let storeys = ok(json!({"op":"storeys","session":s}));
    let upper = storeys["storeys"][1]["guid"].as_str().unwrap().to_string();
    edit(s, "add_wall", None, json!({"start":[0,0],"end":[4,0],"thickness":0.2,"height":3.0,"storey":upper}));
    silent(s, "storey_empty");
}

#[test]
fn a_run_through_a_wall_wants_an_opening_and_gets_one() {
    let _g = setup();
    let s = model(1);
    let w = wall(s, [0.0, 0.0], [5.0, 0.0]);
    let seg = pipe(s, 2.0, 1.0);
    let f = fires(s, "run_through_host");
    assert!(f["guids"].as_array().unwrap().iter().any(|g| g == &json!(w)), "{f}");
    let p = ok(json!({"op":"penetrations","session":s}));
    assert_eq!(p["total"], 1, "{p}");
    let one = &p["penetrations"][0];
    assert_eq!(one["segment"], json!(seg));
    assert_eq!(one["host"], json!(w));
    assert!((one["depth"].as_f64().unwrap() - 0.2).abs() < 1e-6, "{one}");
    assert!(one["angle"].as_f64().unwrap() < 0.1, "{one}");
    assert!(one["opening"].is_null());
    assert_eq!(one["size"]["shape"], "round");
    let d = one["size"]["diameter"].as_f64().unwrap();

    // no clearance given: the one of its system in the palette (hot water: 20 mm on each side)
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["openings"], 1, "{made}");
    silent(s, "run_through_host");
    let p = ok(json!({"op":"penetrations","session":s}));
    assert!(p["penetrations"][0]["opening"].is_string(), "{p}");
    // the table in the columns of mep_openings.csv of SIKKATU: whole millimetres, from the start of the wall's line
    // and from the floor of its storey
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["total"], 1, "{t}");
    let row = t["rows"][0].clone();
    assert_eq!(row["wall"], json!(w));
    assert_eq!(row["level"], "Level 1");
    assert_eq!(row["kind"], "water");
    assert_eq!(row["shape"], "circle");
    assert_eq!(row["offset_mm"], 2000, "{row}");
    assert_eq!(row["axis_z_mm"], 1000, "{row}");
    assert_eq!(row["depth_mm"], 200, "{row}");
    // hot water gets a sleeve by the palette: 100 mm needs 105 inside, PVC-U 140 x 6.4 (127.2); the opening is its
    // outside
    assert!((d - 0.1).abs() < 1e-9, "{d}");
    assert_eq!(row["d_mm"], 140, "{row}");
    assert_eq!(row["sleeve"], true, "{row}");
    assert_eq!(row["sleeve_od_mm"], 140, "{row}");
    assert_eq!(row["device"], json!(seg));
    let csv = ok(json!({"op":"penetration_table","session":s,"format":"csv"}));
    let text = csv["text"].as_str().unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.starts_with("id,wall,level,kind,device,shape,w_mm,h_mm,d_mm,offset_mm,axis_z_mm,x_mm,y_mm,z_mm,depth_mm,slope_deg,sleeve,source"), "{text}");

    // the run moves: the opening is made again where the run is now, in the same step
    let mv = edit(s, "move", Some(&seg), json!({"dx":1.0}));
    assert_eq!(mv["penetrations_remade"], 1, "{mv}");
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["total"], 1, "{t}");
    assert_eq!(t["rows"][0]["offset_mm"], 3000, "{t}");
    silent(s, "run_through_host");
    // one undo takes the move and the new opening back
    ok(json!({"op":"undo","session":s}));
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["rows"][0]["offset_mm"], 2000, "{t}");

    // the run goes: its opening goes with it
    edit(s, "delete", Some(&seg), json!({}));
    let get = |g: &str| ask(&json!({"op":"get","session":s,"guid":g})).0;
    let opening = row["id"].as_str().unwrap().to_string();
    assert_eq!(get(&opening), 404, "the derived opening is gone");
}

#[test]
fn openings_of_two_pipes_side_by_side() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.0, 1.0);
    pipe(s, 2.12, 1.0);
    edit(s, "add_penetrations", None, json!({"clearance":0.02}));
    // two round openings that overlap: the check sees it
    let f = fires(s, "opening_overlap");
    assert_eq!(f["severity"], "error");
    let s = model(1);
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.0, 1.0);
    pipe(s, 2.12, 1.0);
    let made = edit(s, "add_penetrations", None, json!({"clearance":0.02,"merge":true,"merge_gap":0.05}));
    assert_eq!(made["openings"], 1, "{made}");
    silent(s, "opening_overlap");
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["total"], 1, "{t}");
    assert_eq!(t["rows"][0]["shape"], "rect");
    assert_eq!(t["rows"][0]["segments"].as_array().unwrap().len(), 2, "{t}");
}

#[test]
fn a_derived_element_that_lost_its_source() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.0, 1.0);
    let made = edit(s, "add_penetrations", None, json!({"clearance":0.02}));
    let opening = made["created"].as_array().unwrap().iter().filter_map(|g| g.as_str()).find(|g| {
        ok(json!({"op":"get","session":s,"guid":g}))["class"] == "IfcOpeningElement"
    }).unwrap().to_string();
    silent(s, "derived_orphan");
    // another program changed the source: it names a run that is not in the model
    edit(s, "set_prop", Some(&opening), json!({"pset":"SKT_Auto","name":"From","value":"3vB2YO$MX4xv5uCqZZG05x"}));
    let f = fires(s, "derived_orphan");
    assert!(f["msg"].as_str().unwrap().contains("3vB2YO$MX4xv5uCqZZG05x"), "{f}");
}

#[test]
fn the_reply_names_every_code_and_refuses_an_unknown_one() {
    let _g = setup();
    let s = model(1);
    let all = ok(json!({"op":"model_check","session":s}));
    assert_eq!(all["codes"].as_array().unwrap().len(), 40, "{all}");
    for k in ["errors", "warnings", "info", "counts", "findings"] {
        assert!(!all[k].is_null(), "{k}: {all}");
    }
    let (_, v) = ask(&json!({"op":"model_check","session":s,"codes":["nonsense"]}));
    assert_eq!(v["error"]["reason"], "param_bad_value", "{v}");
}

#[test]
fn an_edit_with_check_answers_only_the_findings_it_brought() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [4.0, 0.0]);
    wall(s, [2.0, -2.0], [2.0, 2.0]); // a crossing that was there before
    let d = ok(json!({"op":"edit","session":s,"check":["model_check"],"action":"add_wall",
        "params":{"start":[0.0, 5.0],"end":[4.0, 5.0],"thickness":0.2,"height":3.0}}));
    let c = &d["checks"]["model_check"];
    assert_eq!(c["new"].as_array().unwrap().len(), 0, "{c}");
    assert!(c["counts"]["wall_crossing"].as_u64().unwrap() >= 1, "{c}");
    let d = ok(json!({"op":"edit","session":s,"check":true,"dry_run":true,"action":"add_wall",
        "params":{"start":[1.0, 4.0],"end":[1.0, 6.0],"thickness":0.2,"height":3.0}}));
    let new = d["checks"]["model_check"]["new"].as_array().unwrap().clone();
    assert!(new.iter().any(|f| f["code"] == "wall_crossing"), "{d}");
}

#[test]
fn openings_for_runs_keep_away_from_doors_ends_and_each_other() {
    let _g = setup();
    // 0.15 m from the end of the wall
    let fresh = || {
        ok(json!({"op":"close_all"}));
        model(1)
    };
    let s = fresh();
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 0.15, 1.0);
    edit(s, "add_penetrations", None, json!({}));
    let f = fires(s, "penetration_edge");
    assert!(f["msg"].as_str().unwrap().contains("end of the wall"), "{f}");
    // next to a door
    let s = fresh();
    let w = wall(s, [0.0, 0.0], [5.0, 0.0]);
    edit(s, "add_door", Some(&w), json!({"at":2.0,"width":0.9,"height":2.1}));
    pipe(s, 2.6, 1.0);
    edit(s, "add_penetrations", None, json!({}));
    let f = fires(s, "penetration_edge");
    assert_eq!(f["guids"].as_array().unwrap().len(), 3, "the opening, the wall and the door's opening: {f}");
    // far from both: silent; the clearance comes from the palette (penetration_clearance of hot water)
    let s = fresh();
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.5, 1.0);
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["openings"], 1, "{made}");
    silent(s, "penetration_edge");
    // two openings nearer than twice the larger: fires; merged into one by "2d": silent
    let s = fresh();
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.0, 1.0);
    pipe(s, 2.3, 1.0);
    edit(s, "add_penetrations", None, json!({}));
    let f = fires(s, "penetration_spacing");
    assert!(f["hint"].as_str().unwrap().contains("merge"), "{f}");
    let s = fresh();
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    pipe(s, 2.0, 1.0);
    pipe(s, 2.3, 1.0);
    let made = edit(s, "add_penetrations", None, json!({"merge":true,"merge_gap":"2d"}));
    assert_eq!(made["openings"], 1, "{made}");
    silent(s, "penetration_spacing");
}

#[test]
fn a_room_whose_walls_leave_a_gap() {
    let _g = setup();
    let s = model(1);
    wall(s, [0.0, 0.0], [5.0, 0.0]);
    wall(s, [5.0, 0.0], [5.0, 4.0]);
    wall(s, [5.0, 4.0], [0.0, 4.0]);
    // the last wall stops 0.6 m short of the first
    let w = wall(s, [0.0, 4.0], [0.0, 0.7]);
    let f = fires(s, "space_not_closed");
    assert!(f["msg"].as_str().unwrap().contains("0.60"), "{f}");
    edit(s, "delete", Some(&w), json!({}));
    wall(s, [0.0, 4.0], [0.0, 0.0]);
    silent(s, "space_not_closed");
}
