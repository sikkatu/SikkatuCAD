// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The bill of quantities. The expected sums are those of IfcOpenShell 0.9.0 (volumes of the bodies with their openings
// cut out) and, for runs, the lengths that the program which made a model wrote into it.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

struct Model(u64);

impl Drop for Model {
    fn drop(&mut self) {
        cb_close(self.0);
    }
}

impl Model {
    fn open(path: &Path) -> Model {
        Model(take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap())
    }

    /// `None`: the sample is not on this computer; CI has it.
    fn sample(file: &str) -> Option<Model> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(file);
        if path.is_file() {
            return Some(Model::open(&path));
        }
        assert!(std::env::var_os("CI").is_none(), "{file}: run tests/data/fetch_samples.py");
        None
    }

    fn call(&self, mut request: Value) -> Value {
        request["session"] = json!(self.0);
        request["max_reply_bytes"] = json!(0);
        let request = CString::new(request.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, request.as_ptr()))).unwrap()
    }

    fn bill(&self, mut request: Value) -> Value {
        request["op"] = json!("takeoff");
        let reply = self.call(request);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply["data"].clone()
    }
}

fn rows<'a>(bill: &'a Value, kind: &str) -> Vec<&'a Value> {
    bill["rows"].as_array().unwrap().iter().filter(|r| r["kind"] == kind).collect()
}

fn is(of: &Value, wanted: &[(&str, f64)]) {
    for (key, right) in wanted {
        let got = of[*key].as_f64().unwrap_or_else(|| panic!("no {key}: {of}"));
        assert!((got - right).abs() < 0.0015, "{key}: {got}, right {right}: {of}");
    }
}

/// Thin steel is bought by its mass: three strips of 40 by 2.5 mm, 4 m long, have 0.4 of a cubic decimetre each, which is nothing
/// when it is rounded before it is added up. Concrete with steel in its name has no mass here.
#[test]
fn what_is_of_steel_is_weighed() {
    let strip = |n: &'static str, y: f64| ("IFCMEMBER", n, [0.0, y, 0.0], [4.0, y + 0.04, 0.0025]);
    let cast = vec![strip("S1", 0.0), strip("S2", 1.0), strip("S3", 2.0), ("IFCCOLUMN", "K1", [9.0, 0.0, 0.0], [9.1, 0.1, 3.0])];
    let f = rebar_frame::Frame { cast, bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE };
    let bill = |material: &str| {
        let path = std::env::temp_dir().join(format!("sikkatu-steel-{}-{}.ifc", std::process::id(), material.len()));
        std::fs::write(&path, f.ifc().replace("Concrete B25", material)).unwrap();
        let bill = Model::open(&path).bill(json!({"waste": 10}));
        let _ = std::fs::remove_file(&path);
        bill
    };
    let steel = bill("Steel S235");
    is(rows(&steel, "member")[0], &[("count", 3.0), ("length", 12.0), ("volume", 0.0012), ("mass", 9.42), ("mass_with_waste", 10.362)]);
    is(rows(&steel, "column")[0], &[("volume", 0.03), ("mass", 235.5)]);
    for other in ["Steel reinforced concrete B25", "Timber"] {
        let v = bill(other);
        assert!(v["rows"].as_array().unwrap().iter().all(|r| r["mass"].is_null()), "{other}: {v}");
    }
}

#[test]
fn the_house_of_sikkatu_is_counted() {
    let m = Model::sample("fixtures/sikkatu-house-b.ifc").unwrap();
    let bill = m.bill(json!({"elements": true}));
    let totals = &bill["totals"];
    is(&totals["wall"], &[("count", 51.0), ("length", 149.1), ("area", 354.27), ("volume", 54.03)]);
    // the four slabs of the two roofs, not the roofs once more
    is(&totals["roof"], &[("count", 4.0), ("area", 144.594), ("area_plan", 131.04), ("volume", 36.148)]);
    is(&totals["slab"], &[("count", 11.0), ("area", 96.55), ("volume", 12.553)]);
    is(&totals["column"], &[("count", 19.0), ("length", 119.7), ("volume", 10.773)]);
    is(&totals["beam"], &[("count", 58.0), ("length", 180.0), ("volume", 14.4)]);
    is(&totals["pile"], &[("count", 19.0), ("length", 142.5), ("volume", 12.825)]);
    is(&totals["footing"], &[("volume", 49.572)]);
    // the walls outside and inside are bought apart
    let walls = rows(&bill, "wall");
    assert_eq!(walls.iter().map(|w| (w["thickness"].clone(), w["external"].clone(), w["count"].clone())).collect::<Vec<_>>(), [
        (json!(0.1), json!(false), json!(23)),
        (json!(0.2), json!(true), json!(28)),
    ]);
    assert_eq!(rows(&bill, "window").iter().map(|w| w["count"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 11, 3], "600, 1200 and 1500 wide");

    // every room by its name
    let rooms = rows(&bill, "space");
    assert_eq!(rooms.len(), 15);
    assert_eq!(rooms[0]["name"], "spc-1 Гостиная");
    assert_eq!(rooms[1]["name"], "spc-2 Кухня", "the second room and not the tenth");
    is(rooms[0], &[("area", 25.92), ("perimeter", 21.6), ("volume", 80.352)]);
    is(&totals["space"], &[("area", 207.36), ("volume", 642.816)]);

    // a row is the sum of its elements and a kind the sum of its rows, to the last digit
    for key in ["length", "area", "area_gross", "area_plan", "perimeter", "volume"] {
        let sum = |all: Vec<&Value>| (all.iter().filter_map(|e| e[key].as_f64()).sum::<f64>() * 1000.0).round() / 1000.0;
        for (i, row) in bill["rows"].as_array().unwrap().iter().enumerate() {
            let own: Vec<&Value> = bill["elements"].as_array().unwrap().iter().filter(|e| e["row"] == i).collect();
            assert_eq!(own.len() as u64, row["count"].as_u64().unwrap());
            assert_eq!(sum(own), row[key].as_f64().unwrap_or(0.0), "{key} of {row}");
        }
        for (kind, total) in totals.as_object().unwrap() {
            assert_eq!(sum(rows(&bill, kind)), total[key].as_f64().unwrap_or(0.0), "{key} of {kind}");
        }
    }
}

#[test]
fn a_storey_and_a_kind_are_counted_alone() {
    let m = Model::sample("fixtures/sikkatu-house-b.ifc").unwrap();
    let whole = m.bill(json!({}));
    assert!(whole.get("elements").is_none(), "only when asked for");
    let storeys = m.call(json!({"op": "storeys"}))["data"]["storeys"].clone();
    let parts: Vec<Value> = storeys.as_array().unwrap().iter().map(|s| m.bill(json!({"storey": s["guid"], "kinds": ["wall"]}))).collect();
    assert_eq!(parts.iter().map(|p| p["count"].as_u64().unwrap()).sum::<u64>(), 51);
    assert!(parts.iter().all(|p| p["totals"].as_object().unwrap().keys().all(|k| k == "wall")));
    let volume: f64 = parts.iter().filter_map(|p| p["totals"]["wall"]["volume"].as_f64()).sum();
    is(&whole["totals"]["wall"], &[("volume", volume)]);

    let refused = |request: Value| m.call(request)["error"]["code"].clone();
    assert_eq!(refused(json!({"op": "takeoff", "storey": "nowhere"})), "bad_args");
    assert_eq!(refused(json!({"op": "takeoff", "kinds": ["walls"]})), "bad_args");
    assert_eq!(refused(json!({"op": "takeoff", "format": "pdf"})), "bad_args");
}

#[test]
fn the_bill_is_a_table_too() {
    let m = Model::sample("fixtures/sikkatu-house-b.ifc").unwrap();
    let table = m.bill(json!({"format": "csv"}));
    let lines: Vec<&str> = table["text"].as_str().unwrap().lines().collect();
    assert_eq!(lines[0], "kind,class,name,type,material,thickness,width,height,diameter,external,system,count,length,area,area_gross,area_plan,perimeter,volume,unmeasured,not_cut,waste,count_with_waste,length_with_waste,area_with_waste,volume_with_waste,steel,bar_length,diameter_across,step,step_across,mass,differ,mass_with_waste,of,mark");
    assert_eq!(lines[1], "wall,,,,AAC block G2,0.1,,,,false,,23,71.1,168.24,191.97,,,16.824,,,,,,,,,,,,,,,,,");
    // the material of a column is one name and no layers
    assert!(lines.iter().any(|l| l.starts_with("column,,,,fc' 240 ksc,")), "{lines:?}");
    assert_eq!(lines.len() as u64, 1 + table["total"].as_u64().unwrap());
}

#[test]
fn what_is_bought_is_more_by_the_waste() {
    let m = Model::sample("fixtures/sikkatu-house-b.ifc").unwrap();
    let net = m.bill(json!({}));
    let bill = m.bill(json!({"waste": {"wall": 5, "beam": 10, "window": 7, "slab": 0, "space": 10}}));
    // a wall by its area and its volume, a beam by its length, a window by the piece; what is measured stays
    let walls = &bill["totals"]["wall"];
    is(walls, &[("area", 354.27), ("volume", 54.03), ("waste", 5.0), ("area_with_waste", 371.984), ("volume_with_waste", 56.731)]);
    assert!(walls.get("length_with_waste").is_none() && walls.get("count_with_waste").is_none(), "{walls}");
    is(&bill["totals"]["beam"], &[("length", 180.0), ("length_with_waste", 198.0), ("volume_with_waste", 15.84)]);
    // 4, 11 and 3 windows and 7 %: each row is bought whole
    is(&bill["totals"]["window"], &[("count", 18.0), ("count_with_waste", 21.0)]);
    is(&bill["totals"]["slab"], &[("waste", 0.0), ("area", 96.55), ("area_with_waste", 96.55)]);
    for kind in ["space", "roof"] {
        assert_eq!(bill["totals"][kind], net["totals"][kind], "{kind}");
    }
    for (with, without) in bill["rows"].as_array().unwrap().iter().zip(net["rows"].as_array().unwrap()) {
        assert!(without.as_object().unwrap().iter().all(|(k, x)| with[k] == *x), "{with}");
    }
    // one number for every kind that is bought
    let all = m.bill(json!({"waste": 10}));
    is(&all["totals"]["roof"], &[("area_with_waste", 159.053)]);
    assert!(all["totals"]["space"].get("waste").is_none(), "a room is not bought");
    let table = m.bill(json!({"waste": 10, "kinds": "wall", "format": "csv"}));
    assert_eq!(table["text"].as_str().unwrap().lines().nth(1).unwrap(), "wall,,,,AAC block G2,0.1,,,,false,,23,71.1,168.24,191.97,,,16.824,,,10.0,,,185.064,18.506,,,,,,,,,,");
    for wrong in [json!(-1), json!(101), json!("5"), json!({"walls": 5}), json!({"wall": null})] {
        assert_eq!(m.call(json!({"op": "takeoff", "waste": wrong}))["error"]["code"], "bad_args", "{wrong}");
    }
}

#[test]
fn a_house_of_another_program_is_counted() {
    let Some(m) = Model::sample("data/ref_ifc/AC20-FZK-Haus.ifc") else { return };
    let totals = m.bill(json!({}))["totals"].clone();
    is(&totals["wall"], &[("count", 13.0), ("volume", 54.502)]);
    is(&totals["slab"], &[("count", 2.0), ("area", 219.836), ("area_gross", 235.64), ("volume", 43.967)]);
    is(&totals["roof"], &[("count", 2.0), ("area", 165.122), ("volume", 33.024)]);
    is(&totals["space"], &[("count", 7.0), ("area", 208.546)]);
    is(&totals["stair"], &[("count", 1.0), ("volume", 0.208)]);
    // the rafters are cut out of boards across their length and lean by 30 degrees
    let bill = m.bill(json!({"kinds": "member"}));
    let rafters = rows(&bill, "member");
    assert_eq!(rafters.len(), 1, "{bill}");
    is(rafters[0], &[("count", 42.0), ("width", 0.08), ("height", 0.16), ("volume", 3.402)]);
}

/// A model of IFC2x3 in the way of Revit: no class for a pipe but that of its type, whose name ends with a number.
const RUNS: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('','2026-01-01T00:00:00',(''),(''),'','','');
FILE_SCHEMA(('IFC2X3'));
ENDSEC;
DATA;
#1=IFCPERSON($,'a',$,$,$,$,$,$);
#2=IFCORGANIZATION($,'a',$,$,$);
#3=IFCPERSONANDORGANIZATION(#1,#2,$);
#4=IFCAPPLICATION(#2,'1','a','a');
#5=IFCOWNERHISTORY(#3,#4,$,.ADDED.,$,$,$,0);
#6=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#7=IFCUNITASSIGNMENT((#6));
#8=IFCCARTESIANPOINT((0.,0.,0.));
#9=IFCAXIS2PLACEMENT3D(#8,$,$);
#10=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#9,$);
#11=IFCPROJECT('0000000000000000000011',#5,'p',$,$,$,$,(#10),#7);
#12=IFCLOCALPLACEMENT($,#9);
#13=IFCBUILDINGSTOREY('0000000000000000000013',#5,'1',$,$,#12,$,$,.ELEMENT.,0.);
#14=IFCRELAGGREGATES('0000000000000000000014',#5,$,$,#11,(#13));
#15=IFCDIRECTION((1.,0.));
#16=IFCCARTESIANPOINT((0.,0.));
#17=IFCAXIS2PLACEMENT2D(#16,#15);
#18=IFCDIRECTION((0.,0.,1.));
#20=IFCCIRCLEPROFILEDEF(.AREA.,$,#17,55.);
#21=IFCEXTRUDEDAREASOLID(#20,#9,#18,2000.);
#22=IFCSHAPEREPRESENTATION(#10,'Body','SweptSolid',(#21));
#23=IFCPRODUCTDEFINITIONSHAPE($,$,(#22));
#24=IFCFLOWSEGMENT('0000000000000000000024',#5,'p',$,$,#12,#23,$);
#25=IFCEXTRUDEDAREASOLID(#20,#9,#18,40.);
#26=IFCSHAPEREPRESENTATION(#10,'Body','SweptSolid',(#25));
#27=IFCPRODUCTDEFINITIONSHAPE($,$,(#26));
#28=IFCFLOWSEGMENT('0000000000000000000028',#5,'p',$,$,#12,#27,$);
#29=IFCPIPESEGMENTTYPE('0000000000000000000029',#5,'Pipe:PVC:100001',$,$,$,$,$,$,.NOTDEFINED.);
#30=IFCPIPESEGMENTTYPE('0000000000000000000030',#5,'Pipe:PVC:100002',$,$,$,$,$,$,.NOTDEFINED.);
#31=IFCRELDEFINESBYTYPE('0000000000000000000031',#5,$,$,(#24),#29);
#32=IFCRELDEFINESBYTYPE('0000000000000000000032',#5,$,$,(#28),#30);
#40=IFCRECTANGLEPROFILEDEF(.AREA.,$,#17,150.,400.);
#41=IFCEXTRUDEDAREASOLID(#40,#9,#18,200.);
#42=IFCSHAPEREPRESENTATION(#10,'Body','SweptSolid',(#41));
#43=IFCPRODUCTDEFINITIONSHAPE($,$,(#42));
#44=IFCFLOWSEGMENT('0000000000000000000044',#5,'d',$,$,#12,#43,$);
#45=IFCDUCTSEGMENTTYPE('0000000000000000000045',#5,'Duct',$,$,$,$,$,$,.NOTDEFINED.);
#46=IFCRELDEFINESBYTYPE('0000000000000000000046',#5,$,$,(#44),#45);
#47=IFCPROPERTYSINGLEVALUE('Length',$,IFCLENGTHMEASURE(150.),$);
#48=IFCPROPERTYSET('0000000000000000000048',#5,'Dimensions',$,(#47));
#49=IFCRELDEFINESBYPROPERTIES('0000000000000000000049',#5,$,$,(#44),#48);
#50=IFCFLOWSEGMENT('0000000000000000000050',#5,'d',$,$,#12,$,$);
#51=IFCELEMENTASSEMBLY('0000000000000000000051',#5,'a',$,$,#12,$,$,$,$);
#52=IFCBEAM('0000000000000000000052',#5,'b',$,$,#12,#43,$);
#53=IFCRELAGGREGATES('0000000000000000000053',#5,$,$,#51,(#52));
#60=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000060',#5,$,$,(#24,#28,#44,#50,#51),#13);
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn runs_of_another_program_are_measured_by_their_bodies() {
    let path: PathBuf = std::env::temp_dir().join(format!("takeoff_{}.ifc", std::process::id()));
    std::fs::write(&path, RUNS).unwrap();
    let m = Model::open(&path);
    let bill = m.bill(json!({"elements": true}));
    // one row for the two pipes: the number at the end of the name is that of the element
    let pipes = rows(&bill, "pipe");
    assert_eq!(pipes.len(), 1, "{bill}");
    assert_eq!(pipes[0]["type"], "Pipe:PVC");
    is(pipes[0], &[("count", 2.0), ("diameter", 0.11), ("length", 2.04)]);
    // the duct is 150 long and 400 × 200 wide, though it is swept along the 200; its sheet is 1.2 m round
    is(rows(&bill, "duct")[0], &[("length", 0.15), ("width", 0.4), ("height", 0.2), ("area", 0.18)]);
    // what has no body is counted and said to have no size
    is(rows(&bill, "run")[0], &[("count", 1.0), ("unmeasured", 1.0)]);
    // an assembly is its beam, on the storey of the assembly
    assert!(rows(&bill, "other").is_empty(), "{bill}");
    let beams = rows(&bill, "beam");
    is(beams[0], &[("length", 0.4), ("width", 0.15), ("height", 0.2), ("volume", 0.012)]);
    let beam = bill["elements"].as_array().unwrap().iter().find(|e| e["name"] == "b").unwrap();
    assert_eq!(beam["storey"], "1");
    drop(m);
    std::fs::remove_file(path).unwrap();
}
