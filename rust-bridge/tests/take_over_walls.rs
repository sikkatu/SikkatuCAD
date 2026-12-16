// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C27: walls of other programs become walls of SikkatuCAD (`take_over_walls`): the house of Sikkatu
//! (`tests/fixtures/sikkatu-house-b.ifc`, written by Sikkatu from its sample `house-b`) and FZK-Haus.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-take-over-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    std::fs::copy(here.join("fixtures/sikkatu-house-b.ifc"), d.join("house-b.ifc")).unwrap();
    let fzk = here.join("data/ref_ifc/AC20-FZK-Haus.ifc");
    if fzk.exists() {
        std::fs::copy(fzk, d.join("fzk.ifc")).unwrap();
    }
    call(r#"{"op":"close_all"}"#, false);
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

fn walls(s: u64) -> BTreeSet<String> {
    let f = ok(json!({"op":"find","session":s,"selector":"IfcWall","limit":1000}));
    let list = f["guids"].as_array().or_else(|| f["items"].as_array()).cloned().unwrap_or_default();
    list.iter().filter_map(|x| x.as_str().map(str::to_string).or_else(|| x["guid"].as_str().map(str::to_string))).collect()
}

fn check(s: u64, codes: &[&str]) -> Value {
    ok(json!({"op":"model_check","session":s,"codes":codes}))
}

fn count(c: &Value, code: &str) -> u64 {
    c["counts"][code].as_u64().unwrap_or(0)
}

/// The box of an element: x0, y0, z0, x1, y1, z1 (metres, z up).
fn bbox(s: u64, g: &str) -> Vec<f64> {
    let r = ok(json!({"op":"bbox","session":s,"guid":g}));
    r["bbox"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|x| x.as_f64().unwrap()).collect()
}

fn sets_of(s: u64, g: &str) -> Value {
    ok(json!({"op":"get","session":s,"guid":g}))
}

#[test]
fn the_walls_of_sikkatu_become_ours_keep_their_ids_and_follow_a_moved_wall() {
    let _g = setup();
    let s = ok(json!({"op":"open","file":"house-b.ifc"}))["session"].as_u64().unwrap();
    let before = walls(s);
    assert_eq!(before.len(), 51, "house-b has 51 walls");
    // split_wall refuses a wall of another program and names the way out
    let first = before.iter().next().unwrap().clone();
    let (st, v) = ask(&json!({"op":"edit","session":s,"action":"split_wall","target":first,"params":{"at":0.5}}));
    assert_ne!(st, 200);
    assert!(v["error"]["msg"].as_str().unwrap_or("").contains("take_over_walls"), "{v}");

    let d = ok(json!({"op":"take_over_walls","session":s}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let taken = d["taken"].as_array().unwrap();
    assert_eq!(taken.len(), 51, "every straight wall is taken: left {}", d["left"]);
    assert_eq!(d["left"].as_array().unwrap().len(), 0, "{}", d["left"]);
    // the same GlobalIds, SKT_Element of Sikkatu still there, SKT_Wall added
    assert_eq!(walls(s), before);
    let got = sets_of(s, &first).to_string();
    assert!(got.contains("SKT_Element") && got.contains("SKT_Wall"), "{got}");
    // joined: no wall stops short of another, no room is left open
    let c = check(s, &["wall_end_short", "wall_crossing"]);
    assert_eq!(count(&c, "wall_end_short"), 0, "{c}");
    assert!(d["joins"].as_u64().unwrap_or(0) > 40, "{d}");

    // a second time: nothing more to take
    let again = ok(json!({"op":"take_over_walls","session":s}));
    assert_eq!(again["taken"].as_array().map_or(0, |a| a.len()), 0, "{again}");

    // an outer wall moves out: the walls that stand on it follow, and still no gaps
    let rep: Vec<(String, f64, f64)> = before
        .iter()
        .map(|g| {
            let b = bbox(s, g);
            (g.clone(), b[4], b[3] - b[0])
        })
        .collect();
    // the northmost long wall
    let (north, top, _) = rep.iter().filter(|r| r.2 > 3.0).max_by(|a, b| a.1.total_cmp(&b.1)).cloned().unwrap();
    let mv = ok(json!({"op":"edit","session":s,"action":"move","target":north,"params":{"dy":0.5,"drag_joined":true}}));
    assert_eq!(mv["validate"]["new_errors"], 0, "{mv}");
    assert!(mv["changed"].as_array().map_or(0, |c| c.len()) >= 3, "the walls that stand on it follow: {mv}");
    let b = bbox(s, &north);
    assert!((b[4] - top - 0.5).abs() < 0.01, "{b:?}");
    let c = check(s, &["wall_end_short"]);
    assert_eq!(count(&c, "wall_end_short"), 0, "{c}");
}

#[test]
fn fzk_haus_gives_its_straight_walls_and_names_the_others() {
    let _g = setup();
    if !DIR.get().unwrap().join("fzk.ifc").exists() {
        eprintln!("no FZK-Haus (tests/data/fetch_samples.py)");
        return;
    }
    let s = ok(json!({"op":"open","file":"fzk.ifc"}))["session"].as_u64().unwrap();
    let before = walls(s);
    let d = ok(json!({"op":"edit","session":s,"action":"take_over_walls","params":{}}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let taken = d["taken"].as_array().unwrap();
    let left = d["left"].as_array().unwrap();
    assert_eq!(taken.len() + left.len(), before.len());
    assert!(taken.len() >= 9, "the walls of the ground floor are straight boxes: {d}");
    for l in left {
        assert!(!l["why"].as_str().unwrap_or("").is_empty() && l["guid"].is_string(), "{l}");
    }
    // the layers of ArchiCAD stay: thickness = their sum
    for t in taken {
        let r = ok(json!({"op":"quick_report","session":s,"guid":t["guid"]}));
        if let Some(sum) = r["layers_thickness"].as_f64() {
            assert!((sum - r["thickness"].as_f64().unwrap()).abs() < 0.006, "{r}");
        }
    }
    assert_eq!(walls(s), before);
    let c = check(s, &["wall_end_short"]);
    assert_eq!(count(&c, "wall_end_short"), 0, "{c}");
}

/// Two walls of another program under a roof, written as Sikkatu writes one: the side in the plane of the axis swept
/// across the thickness. A top that slopes from end to end is taken with its two heights; a gable is left.
const SLOPES: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');
FILE_NAME('slopes.ifc','2026-01-01T00:00:00',(''),(''),'test','test','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCAXIS2PLACEMENT3D(#1,$,$);
#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#4=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);
#7=IFCUNITASSIGNMENT((#3,#4));
#8=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,0.00001,#2,$);
#9=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#8,$,.MODEL_VIEW.,$);
#10=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Axis','Model',*,*,*,*,#8,$,.GRAPH_VIEW.,$);
#11=IFCPROJECT('2Nm2kR5g25vRhRm3FH6sBK',$,'slopes',$,$,$,$,(#8),#7);
#12=IFCLOCALPLACEMENT($,#2);
#13=IFCSITE('2447fzhoE8pA7vvgIGRKyX',$,'site',$,$,#12,$,$,.ELEMENT.,$,$,$,$,$);
#14=IFCLOCALPLACEMENT(#12,#2);
#15=IFCBUILDING('0xxMc_fuI6zRngnqIkiO71',$,'house',$,$,#14,$,$,.ELEMENT.,$,$,$);
#16=IFCLOCALPLACEMENT(#14,#2);
#17=IFCBUILDINGSTOREY('1oe63b1sM7zf7SWu$SON3h',$,'Level 1',$,$,#16,$,$,.ELEMENT.,0.);
#30=IFCRELAGGREGATES('0Fx6bGwhgB5vPDsNpQxtpj',$,$,$,#11,(#13));
#31=IFCRELAGGREGATES('0GXUxuCVA57ffvPIfi7w4x',$,$,$,#13,(#15));
#32=IFCRELAGGREGATES('3QdozWzdYEpALN856zIjTG',$,$,$,#15,(#17));
#40=IFCDIRECTION((0.,0.,1.));
#41=IFCDIRECTION((1.,0.,0.));
#42=IFCAXIS2PLACEMENT3D(#1,#40,#41);
#43=IFCLOCALPLACEMENT(#16,#42);
#50=IFCCARTESIANPOINT((0.,0.));
#51=IFCCARTESIANPOINT((6000.,0.));
#52=IFCPOLYLINE((#50,#51));
#53=IFCSHAPEREPRESENTATION(#10,'Axis','Curve2D',(#52));
#60=IFCCARTESIANPOINT((0.,0.));
#61=IFCCARTESIANPOINT((6000.,0.));
#62=IFCCARTESIANPOINT((6000.,3500.));
#63=IFCCARTESIANPOINT((0.,2500.));
#64=IFCPOLYLINE((#60,#61,#62,#63,#60));
#65=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#64);
#66=IFCCARTESIANPOINT((0.,100.,0.));
#67=IFCDIRECTION((0.,-1.,0.));
#68=IFCAXIS2PLACEMENT3D(#66,#67,#41);
#69=IFCEXTRUDEDAREASOLID(#65,#68,#40,200.);
#70=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#69));
#71=IFCPRODUCTDEFINITIONSHAPE($,$,(#53,#70));
#72=IFCWALL('2q_moT1$M7ghcDT9nsSr1N',$,'slope',$,$,#43,#71,$,.SOLIDWALL.);
#80=IFCCARTESIANPOINT((0.,5000.,0.));
#81=IFCAXIS2PLACEMENT3D(#80,#40,#41);
#82=IFCLOCALPLACEMENT(#16,#81);
#83=IFCCARTESIANPOINT((6000.,2500.));
#84=IFCCARTESIANPOINT((3000.,4000.));
#85=IFCPOLYLINE((#60,#61,#83,#84,#63,#60));
#86=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#85);
#87=IFCEXTRUDEDAREASOLID(#86,#68,#40,200.);
#88=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#87));
#89=IFCPOLYLINE((#50,#51));
#90=IFCSHAPEREPRESENTATION(#10,'Axis','Curve2D',(#89));
#91=IFCPRODUCTDEFINITIONSHAPE($,$,(#90,#88));
#92=IFCWALL('0yBMqfsgk75wXs8ni3aRlC',$,'gable',$,$,#82,#91,$,.SOLIDWALL.);
#99=IFCRELCONTAINEDINSPATIALSTRUCTURE('0IRPDMA9s27BUB_O5u4aOl',$,$,$,(#72,#92),#17);
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn a_wall_under_a_slope_keeps_both_heights_and_a_gable_is_left() {
    let _g = setup();
    std::fs::write(DIR.get().unwrap().join("slopes.ifc"), SLOPES).unwrap();
    let s = ok(json!({"op":"open","file":"slopes.ifc"}))["session"].as_u64().unwrap();
    let d = ok(json!({"op":"take_over_walls","session":s}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let taken = d["taken"].as_array().unwrap();
    assert_eq!(taken.len(), 1, "{d}");
    assert_eq!(taken[0]["name"], "slope");
    assert!((taken[0]["height"].as_f64().unwrap() - 2.5).abs() < 0.001 && (taken[0]["height_end"].as_f64().unwrap() - 3.5).abs() < 0.001, "{d}");
    assert!((taken[0]["thickness"].as_f64().unwrap() - 0.2).abs() < 0.001, "{d}");
    let left = d["left"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["name"], "gable");
    assert!(left[0]["why"].as_str().unwrap().contains("not one straight line"), "{left:?}");
    // the new body: the level box clipped under the slope, from the floor up to 3.5 at the far end
    let b = bbox(s, "2q_moT1$M7ghcDT9nsSr1N");
    assert!(b[2].abs() < 0.01 && (b[5] - 3.5).abs() < 0.01, "{b:?}");
    let r = ok(json!({"op":"quick_report","session":s,"guid":"2q_moT1$M7ghcDT9nsSr1N"}));
    // gross area of the side: 6 × (2.5 + 3.5) / 2 = 18 m² when the report measures the body
    assert!(r["length"].as_f64().is_some(), "{r}");
}
