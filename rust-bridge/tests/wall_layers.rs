// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Insulation and facing in front of a wall that are elements of their own (IfcCovering). A wall is moved, turned, copied, made
// thicker, split and deleted, and gets windows and doors: what comes of its layers is reckoned by hand.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::fmt::Write as _;
use std::path::PathBuf;

use cadbridge::api_global::call;
use rebar_frame::turn;
use serde_json::{json, Value};

fn ask(req: &Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"))
}

struct House(u64, PathBuf);

impl Drop for House {
    fn drop(&mut self) {
        ask(&json!({"op": "close", "session": self.0}));
        let _ = std::fs::remove_file(&self.1);
    }
}

const WALL: &str = "1000000000000000000001";
const WOOL: &str = "1000000000000000000002";
const BRICK: &str = "1000000000000000000003";

/// A wall 4 m long, 0.1 thick and 3 high along the axis x, with 0.1 of wool in front of it and 0.12 of brick before that, both
/// 0.1 lower than the wall, and a beam over it. `plain`: the brick is a shape that no opening can be drawn into.
fn model(plain: bool) -> String {
    let mut s = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#2,$);\n\
         #4=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#5=IFCUNITASSIGNMENT((#4));\n#6=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#5);\n\
         #7=IFCLOCALPLACEMENT($,#2);\n#8=IFCBUILDINGSTOREY('0000000000000000000002',$,'Level 1',$,$,#7,$,$,.ELEMENT.,0.);\n\
         #9=IFCRELAGGREGATES('0000000000000000000003',$,$,$,#6,(#8));\n#10=IFCDIRECTION((0.,0.,1.));\n#11=IFCDIRECTION((0.,-1.,0.));\n#12=IFCDIRECTION((1.,0.,0.));\n\
         #13=IFCCARTESIANPOINT((2.,0.));\n#14=IFCAXIS2PLACEMENT2D(#13,$);\n#15=IFCRECTANGLEPROFILEDEF(.AREA.,$,#14,4.,0.1);\n#16=IFCEXTRUDEDAREASOLID(#15,#2,#10,3.);\n\
         #17=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#16));\n#52=IFCCARTESIANPOINT((0.,0.));\n#53=IFCCARTESIANPOINT((4.,0.));\n#54=IFCPOLYLINE((#52,#53));\n#55=IFCSHAPEREPRESENTATION(#3,'Axis','Curve2D',(#54));\n#18=IFCPRODUCTDEFINITIONSHAPE($,$,(#55,#17));\n#19=IFCLOCALPLACEMENT(#7,#2);\n",
    );
    writeln!(s, "#20=IFCWALL('{WALL}',$,'W1',$,$,#19,#18,$,$);").unwrap();
    for (n, x, z) in [(21, 0.0, -0.1), (22, 4.0, -0.1), (23, 4.0, 3.0), (24, 0.0, 3.0)] {
        writeln!(s, "#{n}=IFCCARTESIANPOINT(({x:.3},{z:.3}));").unwrap();
    }
    s += "#25=IFCPOLYLINE((#21,#22,#23,#24,#21));\n#26=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#25);\n#27=IFCCARTESIANPOINT((2.,1.45));\n#28=IFCAXIS2PLACEMENT2D(#27,$);\n#29=IFCRECTANGLEPROFILEDEF(.AREA.,$,#28,4.,3.1);\n";
    for (n, guid, name, kind, y, thick, profile) in [(30, WOOL, "wool", "INSULATION", -0.05, 0.1, 26), (40, BRICK, "brick", "CLADDING", -0.15, 0.12, if plain { 29 } else { 26 })] {
        writeln!(
            s,
            "#{}=IFCCARTESIANPOINT((0.,{y:.3},0.));\n#{}=IFCAXIS2PLACEMENT3D(#{n},#11,#12);\n#{}=IFCEXTRUDEDAREASOLID(#{profile},#{},#10,{thick:.3});\n#{}=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#{}));\n\
             #{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n#{}=IFCLOCALPLACEMENT(#7,#2);\n#{}=IFCCOVERING('{guid}',$,'W1 {name}',$,$,#{},#{},$,.{kind}.);\n#{}=IFCMATERIAL('{name}',$,$);\n#{}=IFCRELASSOCIATESMATERIAL('20000000000000000000{n}',$,$,$,(#{}),#{});",
            n, n + 1, n + 2, n + 1, n + 3, n + 2, n + 4, n + 3, n + 5, n + 6, n + 5, n + 4, n + 7, n + 8, n + 6, n + 7
        )
        .unwrap();
    }
    writeln!(s, "#50=IFCRELCOVERSBLDGELEMENTS('3000000000000000000001',$,$,$,#20,(#36,#46));\n#51=IFCRELCONTAINEDINSPATIALSTRUCTURE('3000000000000000000002',$,$,$,(#20,#36,#46),#8);\nENDSEC;\nEND-ISO-10303-21;").unwrap();
    s
}

impl House {
    fn open(name: &str, plain: bool) -> House {
        let path = std::env::temp_dir().join(format!("sikkatu-layers-{name}-{}.ifc", std::process::id()));
        std::fs::write(&path, model(plain)).unwrap();
        let v = ask(&json!({"op": "open", "path": path}));
        House(v["data"]["session"].as_u64().unwrap_or_else(|| panic!("{v}")), path)
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.0);
        let v = ask(&req);
        assert_eq!(v["ok"], true, "{req} -> {v}");
        v["data"].clone()
    }

    #[track_caller]
    fn edit(&self, target: &str, action: &str, params: Value) -> Value {
        let target = if target.is_empty() { Value::Null } else { json!(target) };
        let v = self.op(json!({"op": "edit", "target": target, "action": action, "params": params}));
        assert!(v["validate"].is_null() || v["validate"]["new_errors"] == 0, "{action}: {}", v["validate"]);
        v
    }

    #[track_caller]
    fn cube(&self, g: &str) -> [f64; 6] {
        let b = self.op(json!({"op": "bbox", "guid": g}));
        let b: Vec<f64> = b["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        b.try_into().unwrap()
    }

    /// The volume of the wool and that of the brick.
    #[track_caller]
    fn volumes(&self) -> [f64; 2] {
        [WOOL, BRICK].map(|g| self.op(json!({"op": "quick_report", "guid": g}))["volume"].as_f64().unwrap())
    }

    fn all(&self, class: &str) -> Vec<String> {
        self.op(json!({"op": "find", "selector": class, "limit": 100}))["items"].as_array().unwrap().iter().map(|i| i["guid"].as_str().unwrap().to_string()).collect()
    }

    fn front(&self, g: &str) -> Value {
        self.op(json!({"op": "quick_report", "guid": g}))["in_front"].clone()
    }
}

#[track_caller]
fn near(a: &[f64], b: &[f64]) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 6e-4), "{a:?} and not {b:?}");
}

/// The area of the layers without openings, and their volumes when `less` of it is taken out.
fn left(less: f64) -> [f64; 2] {
    let a = 4.0 * 3.1 - less;
    [a * 0.1, a * 0.12]
}

#[test]
fn layers_go_where_their_wall_goes() {
    let _turn = turn();
    let h = House::open("goes", false);
    assert_eq!(h.front(WALL), json!([{"guid": WOOL, "kind": "INSULATION", "material": "wool", "thickness": 0.1}, {"guid": BRICK, "kind": "CLADDING", "material": "brick", "thickness": 0.12}]));
    h.edit(WALL, "move", json!({"dx": 1.0, "dy": 2.0, "dz": 0.0}));
    near(&h.cube(WOOL), &[1.0, 1.85, -0.1, 5.0, 1.95, 3.0]);
    near(&h.cube(BRICK), &[1.0, 1.73, -0.1, 5.0, 1.85, 3.0]);
    h.edit(WALL, "move_normal", json!({"by": 0.5}));
    let by = h.cube(WALL)[1] - 1.95;
    assert!((by.abs() - 0.5).abs() < 1e-6, "{by}");
    near(&h.cube(BRICK), &[1.0, 1.73 + by, -0.1, 5.0, 1.85 + by, 3.0]);
    // a quarter of a turn: the brick is as far from the middle of the wall as it was
    let far = |h: &House| { let (w, b) = (h.cube(WALL), h.cube(BRICK)); [0, 1].map(|i| (w[i] + w[i + 3] - b[i] - b[i + 3]) / 2.0) };
    let was = far(&h);
    h.edit(WALL, "rotate", json!({"deg": 90}));
    let now = far(&h);
    near(&[was[0], was[1].abs()], &[now[1], now[0].abs()]);
    // ---- one step takes all of it back
    for _ in 0..3 {
        h.op(json!({"op": "undo"}));
    }
    near(&h.cube(BRICK), &[0.0, -0.27, -0.1, 4.0, -0.15, 3.0]);
}

#[test]
fn a_copy_has_layers_of_its_own_and_a_wall_that_is_gone_leaves_none() {
    let _turn = turn();
    let h = House::open("copy", false);
    let copy = h.edit(WALL, "clone", json!({"dx": 0.0, "dy": 5.0, "dz": 0.0}))["new_guid"].as_str().unwrap().to_string();
    let front = h.front(&copy);
    assert_eq!(front.as_array().map(Vec::len), Some(2), "{front}");
    let brick = front[1]["guid"].as_str().unwrap();
    assert_ne!(brick, BRICK);
    near(&h.cube(brick), &[0.0, 4.73, -0.1, 4.0, 4.85, 3.0]);
    // a storey over it with the same walls has the layers too
    let storey = h.all("IfcBuildingStorey").remove(0);
    h.edit(&storey, "duplicate_storey", json!({}));
    let walls = h.all("IfcWall");
    assert_eq!((walls.len(), h.all("IfcCovering").len()), (4, 8));
    let fronts: Vec<Value> = walls.iter().map(|w| h.front(w)).collect();
    assert!(fronts.iter().all(|f| f.as_array().map(Vec::len) == Some(2)), "{fronts:?}");
    // ---- the wall is deleted with what stood before it, and the reply names all of that
    let gone = h.edit(WALL, "delete", json!({}));
    let named: Vec<&str> = gone["deleted"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!([WALL, WOOL, BRICK].iter().all(|g| named.contains(g)), "{named:?}");
    assert_eq!(h.all("IfcCovering").len(), 6);
    let left = h.all("IfcCovering");
    assert!(!left.iter().any(|g| g == WOOL || g == BRICK));
}

#[test]
fn an_opening_of_the_wall_is_one_of_its_layers() {
    let _turn = turn();
    let h = House::open("opening", false);
    near(&h.volumes(), &left(0.0));
    let made = h.edit(WALL, "add_window", json!({"at": 1.0, "width": 1.2, "height": 1.4, "sill": 0.8}));
    near(&h.volumes(), &left(1.2 * 1.4));
    let changed: Vec<&str> = made["changed"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(changed.contains(&WOOL) && changed.contains(&BRICK), "{changed:?}");
    let window = h.all("IfcWindow").remove(0);
    // along the wall: the old place is closed and the new one open
    h.edit(&window, "slide", json!({"along": 0.7}));
    near(&h.volumes(), &left(1.2 * 1.4));
    h.edit(&window, "resize_opening", json!({"width": 0.9, "height": 1.0}));
    near(&h.volumes(), &left(0.9));
    // a door goes down to the floor of the storey, and the layers go on under it
    h.edit(WALL, "add_door", json!({"at": 0.5, "width": 0.8, "height": 2.1}));
    near(&h.volumes(), &left(0.9 + 0.8 * 2.1));
    // the wall in two: every opening stays where it is in the layers
    h.edit(WALL, "move", json!({"dx": 0.0, "dy": 1.0, "dz": 0.0}));
    near(&h.volumes(), &left(0.9 + 0.8 * 2.1));
    h.edit(&window, "delete", json!({}));
    near(&h.volumes(), &left(0.8 * 2.1));
}

/// A wall of the program itself that gets another thickness: its layers stay on its face.
#[test]
fn layers_stay_on_the_face_of_a_wall_that_gets_thicker() {
    let _turn = turn();
    let h = House::open("face", false);
    let r = h.edit("", "take_over_walls", json!({"targets": [WALL]}));
    assert_eq!(r["taken"].as_array().map(Vec::len), Some(1), "{r}");
    let was = h.cube(WALL);
    h.edit(WALL, "set_wall_layers", json!({"layers": [{"material": "Concrete", "thickness": 0.2}]}));
    let now = h.cube(WALL);
    assert!((now[4] - now[1] - 0.2).abs() < 1e-3 && (was[1] - now[1]).abs() > 0.01, "{was:?} {now:?}");
    near(&[h.cube(WOOL)[4], h.cube(BRICK)[4]], &[now[1], now[1] - 0.1]);
    // ---- and one that is split has given its window to the other part
    h.edit(WALL, "add_window", json!({"at": 2.5, "width": 1.0, "height": 1.0, "sill": 1.0}));
    near(&h.volumes(), &left(1.0));
    let r = h.edit(WALL, "split_wall", json!({"at": 1.5}));
    near(&h.volumes(), &left(1.0));
    assert!(r["layers_left"].is_null(), "{r}");
}

/// A layer whose shape no opening can be drawn into stays as it is, and the reply says how many there are.
#[test]
fn a_layer_of_another_shape_is_told() {
    let _turn = turn();
    let h = House::open("plain", true);
    let r = h.edit(WALL, "add_window", json!({"at": 1.0, "width": 1.0, "height": 1.0, "sill": 1.0}));
    assert_eq!(r["layers_left"], 1, "{r}");
    let v = h.volumes();
    near(&v, &[left(1.0)[0], left(0.0)[1]]);
}

/// The plan of the storey shows the layers as they are cut, with an outline and the hatch of what is solid, and measures the house over them.
#[test]
fn a_plan_shows_the_layers_and_measures_over_them() {
    let _turn = turn();
    let h = House::open("plan", false);
    h.edit(WALL, "add_window", json!({"at": 1.0, "width": 1.0, "height": 1.5, "sill": 0.8}));
    let text = h.op(json!({"op": "plan_sheet", "lang": "en"}))["text"].as_str().unwrap().to_string();
    let layer = "WALL-LAYER";
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let on = lines.windows(2).filter(|w| w[0] == "8" && w[1] == layer).count();
    // the wool and the brick on both sides of the window
    assert_eq!(on, 4, "{on} outlines");
    // 0.1 + 0.1 + 0.12 across the wall
    assert!(lines.contains(&"320"), "the size over the layers is not there");
    let bare = House::open("bare", false);
    bare.edit(BRICK, "delete", json!({}));
    bare.edit(WOOL, "delete", json!({}));
    let text = bare.op(json!({"op": "plan_sheet", "lang": "en"}))["text"].as_str().unwrap().to_string();
    assert!(!text.contains(layer), "a layer that nothing is on");
}
