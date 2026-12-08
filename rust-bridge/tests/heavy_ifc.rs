// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// ТЗ 2, С3 (T18/T19): a synthetic two-storey house with piles, a pile cap and up to thousands of `IfcReinforcingBar`,
// written as STEP text by a template, in two variants: every bar has its own `IfcSweptDiskSolid`, or one body is
// shared through `IfcMappedItem`. The files are not kept in the repository. The test below checks that every class
// of the house gets a mesh; `write_heavy_files` (ignored) writes the 5000-bar files for the measurement:
//   HEAVY_OUT=/tmp/heavy cargo test --release --features cli --test heavy_ifc -- --ignored write_heavy_files
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use cadbridge::api_global::call;
use serde_json::{json, Value};

const IFC64: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

fn guid(n: u64) -> String {
    let v: u128 = (n as u128) * 2_654_435_761 + 12_345;
    let mut s = String::with_capacity(22);
    s.push(IFC64[((v >> 126) & 3) as usize] as char);
    for i in 0..21 {
        s.push(IFC64[((v >> (120 - 6 * i)) & 63) as usize] as char);
    }
    s
}

fn r(x: f64) -> String {
    format!("{x:.6}")
}

struct Step {
    out: String,
    n: u32,
    g: u64,
}

impl Step {
    fn e(&mut self, body: &str) -> u32 {
        self.n += 1;
        let _ = writeln!(self.out, "#{}={};", self.n, body);
        self.n
    }
    fn guid(&mut self) -> String {
        self.g += 1;
        guid(self.g)
    }
    fn point(&mut self, x: f64, y: f64, z: f64) -> u32 {
        self.e(&format!("IFCCARTESIANPOINT(({},{},{}))", r(x), r(y), r(z)))
    }
    fn axis3(&mut self, x: f64, y: f64, z: f64) -> u32 {
        let p = self.point(x, y, z);
        self.e(&format!("IFCAXIS2PLACEMENT3D(#{p},$,$)"))
    }
}

/// The text of a house: 2 storeys, 8 walls, 2 slabs, 6 columns, 6 piles, a pile cap and `bars` reinforcing bars.
/// `mapped`: one shared bar body (`IfcRepresentationMap` + `IfcMappedItem`), else a body of its own for every bar.
pub fn heavy_house(bars: usize, mapped: bool) -> String {
    heavy_house_with(bars, mapped, false)
}

/// As [`heavy_house`]; `bent`: the axis of a bar is an `IfcIndexedPolyCurve` (a vertical line, a quarter circle and a
/// horizontal line), the way bent bars are written by the drawing programs.
pub fn heavy_house_with(bars: usize, mapped: bool, bent: bool) -> String {
    let mut s = Step { out: String::new(), n: 0, g: 0 };
    s.out.push_str("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\n");
    s.out.push_str("FILE_NAME('heavy.ifc','2026-12-08T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    let wcs = s.axis3(0.0, 0.0, 0.0);
    let ctx = s.e(&format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{wcs},$)"));
    let sub = s.e(&format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"));
    let si = s.e("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    let units = s.e(&format!("IFCUNITASSIGNMENT((#{si}))"));
    let g = s.guid();
    let project = s.e(&format!("IFCPROJECT('{g}',$,'Heavy house',$,$,$,$,(#{ctx}),#{units})"));
    let pl_site = s.e(&format!("IFCLOCALPLACEMENT($,#{wcs})"));
    let g = s.guid();
    let site = s.e(&format!("IFCSITE('{g}',$,'Site',$,$,#{pl_site},$,$,.ELEMENT.,$,$,$,$,$)"));
    let pl_b = s.e(&format!("IFCLOCALPLACEMENT(#{pl_site},#{wcs})"));
    let g = s.guid();
    let building = s.e(&format!("IFCBUILDING('{g}',$,'House',$,$,#{pl_b},$,$,.ELEMENT.,$,$,$)"));
    let mut storeys = Vec::new();
    for (i, elev) in [0.0, 3.0].into_iter().enumerate() {
        let ax = s.axis3(0.0, 0.0, elev);
        let pl = s.e(&format!("IFCLOCALPLACEMENT(#{pl_b},#{ax})"));
        let g = s.guid();
        let st = s.e(&format!("IFCBUILDINGSTOREY('{g}',$,'Level {i}',$,$,#{pl},$,$,.ELEMENT.,{})", r(elev)));
        storeys.push((st, pl));
    }
    let g = s.guid();
    s.e(&format!("IFCRELAGGREGATES('{g}',$,$,$,#{project},(#{site}))"));
    let g = s.guid();
    s.e(&format!("IFCRELAGGREGATES('{g}',$,$,$,#{site},(#{building}))"));
    let g = s.guid();
    s.e(&format!("IFCRELAGGREGATES('{g}',$,$,$,#{building},(#{},#{}))", storeys[0].0, storeys[1].0));

    let origin = s.axis3(0.0, 0.0, 0.0);
    let up = s.e("IFCDIRECTION((0.,0.,1.))");
    let down = s.e("IFCDIRECTION((0.,0.,-1.))");
    let mut contained: Vec<Vec<u32>> = vec![Vec::new(), Vec::new()];

    // a body: an extruded profile; `profile` is an entity number
    let body = |s: &mut Step, profile: u32, dir: u32, depth: f64| -> u32 {
        let solid = s.e(&format!("IFCEXTRUDEDAREASOLID(#{profile},#{origin},#{dir},{})", r(depth)));
        let rep = s.e(&format!("IFCSHAPEREPRESENTATION(#{sub},'Body','SweptSolid',(#{solid}))"));
        s.e(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    };
    let rect = |s: &mut Step, dx: f64, dy: f64| -> u32 {
        let c = s.e(&format!("IFCCARTESIANPOINT(({},{}))", r(dx / 2.0), r(dy / 2.0)));
        let a = s.e(&format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
        s.e(&format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{a},{},{})", r(dx), r(dy)))
    };
    let place = |s: &mut Step, storey: usize, x: f64, y: f64, z: f64| -> u32 {
        let a = s.axis3(x, y, z);
        s.e(&format!("IFCLOCALPLACEMENT(#{},#{a})", storeys[storey].1))
    };

    // walls: the outline of 10 x 7 m, 4 per storey
    for st in 0..2usize {
        for (k, (x, y, dx, dy)) in [(0.0, 0.0, 10.0, 0.25), (0.0, 6.75, 10.0, 0.25), (0.0, 0.25, 0.25, 6.5), (9.75, 0.25, 0.25, 6.5)].into_iter().enumerate() {
            let prof = rect(&mut s, dx, dy);
            let pds = body(&mut s, prof, up, 2.8);
            let pl = place(&mut s, st, x, y, 0.0);
            let g = s.guid();
            let w = s.e(&format!("IFCWALL('{g}',$,'Wall {st}.{k}',$,$,#{pl},#{pds},$,.NOTDEFINED.)"));
            contained[st].push(w);
        }
    }
    // slabs
    for st in 0..2usize {
        let prof = rect(&mut s, 10.0, 7.0);
        let pds = body(&mut s, prof, down, 0.2);
        let pl = place(&mut s, st, 0.0, 0.0, 0.0);
        let g = s.guid();
        let e = s.e(&format!("IFCSLAB('{g}',$,'Slab {st}',$,$,#{pl},#{pds},$,.FLOOR.)"));
        contained[st].push(e);
    }
    // columns: 3 per storey
    for st in 0..2usize {
        for k in 0..3 {
            let prof = rect(&mut s, 0.4, 0.4);
            let pds = body(&mut s, prof, up, 2.8);
            let pl = place(&mut s, st, 2.0 + 3.0 * k as f64, 3.0, 0.0);
            let g = s.guid();
            let e = s.e(&format!("IFCCOLUMN('{g}',$,'Column {st}.{k}',$,$,#{pl},#{pds},$,.COLUMN.)"));
            contained[st].push(e);
        }
    }
    // piles (round, below the ground) and the pile cap
    for k in 0..6 {
        let c = s.e("IFCCARTESIANPOINT((0.,0.))");
        let a = s.e(&format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
        let prof = s.e(&format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{a},0.25)"));
        let pds = body(&mut s, prof, down, 8.0);
        let pl = place(&mut s, 0, 1.0 + 1.6 * k as f64, 3.5, -0.6);
        let g = s.guid();
        let e = s.e(&format!("IFCPILE('{g}',$,'Pile {k}',$,$,#{pl},#{pds},$,.DRIVEN.,$)"));
        contained[0].push(e);
    }
    {
        let prof = rect(&mut s, 10.0, 2.0);
        let pds = body(&mut s, prof, up, 0.6);
        let pl = place(&mut s, 0, 0.0, 2.5, -0.6);
        let g = s.guid();
        let e = s.e(&format!("IFCFOOTING('{g}',$,'Pile cap',$,$,#{pl},#{pds},$,.PILE_CAP.)"));
        contained[0].push(e);
    }

    // reinforcing bars: a vertical tube of 1.2 m, radius 8 mm, on a grid of 0.12 m over the pile cap
    let cols = ((bars as f64).sqrt().ceil() as usize).max(1);
    // the axis of a bar at (x, y, 0): a straight line, or a vertical line + quarter circle + horizontal line
    let directrix = |s: &mut Step, x: f64, y: f64| -> u32 {
        if bent {
            let pts = s.e(&format!(
                "IFCCARTESIANPOINTLIST3D((({0},{1},0.),({0},{1},0.5),({2},{1},0.570711),({3},{1},0.6),({4},{1},0.6)))",
                r(x), r(y), r(x + 0.029289), r(x + 0.1), r(x + 0.6)
            ));
            s.e(&format!("IFCINDEXEDPOLYCURVE(#{pts},(IFCLINEINDEX((1,2)),IFCARCINDEX((2,3,4)),IFCLINEINDEX((4,5))),.F.)"))
        } else {
            let p0 = s.point(x, y, 0.0);
            let p1 = s.point(x, y, 1.2);
            s.e(&format!("IFCPOLYLINE((#{p0},#{p1}))"))
        }
    };
    let shared = if mapped {
        let line = directrix(&mut s, 0.0, 0.0);
        let solid = s.e(&format!("IFCSWEPTDISKSOLID(#{line},0.008,$,$,$)"));
        let rep = s.e(&format!("IFCSHAPEREPRESENTATION(#{sub},'Body','AdvancedSweptSolid',(#{solid}))"));
        let map = s.e(&format!("IFCREPRESENTATIONMAP(#{origin},#{rep})"));
        let g = s.guid();
        s.e(&format!("IFCREINFORCINGBARTYPE('{g}',$,'Bar type',$,$,$,(#{map}),$,$,.MAIN.,0.016,$,1.2,$,$)"));
        Some(map)
    } else {
        None
    };
    let mut bar_ids = Vec::with_capacity(bars);
    for i in 0..bars {
        let (cx, cy) = ((i % cols) as f64 * 0.12, (i / cols) as f64 * 0.12);
        let pds = if let Some(map) = shared {
            let p = s.point(cx, cy, 0.0);
            let op = s.e(&format!("IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#{p},1.,$)"));
            let mi = s.e(&format!("IFCMAPPEDITEM(#{map},#{op})"));
            let rep = s.e(&format!("IFCSHAPEREPRESENTATION(#{sub},'Body','MappedRepresentation',(#{mi}))"));
            s.e(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
        } else {
            let line = directrix(&mut s, cx, cy);
            let solid = s.e(&format!("IFCSWEPTDISKSOLID(#{line},0.008,$,$,$)"));
            let rep = s.e(&format!("IFCSHAPEREPRESENTATION(#{sub},'Body','AdvancedSweptSolid',(#{solid}))"));
            s.e(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
        };
        let pl = place(&mut s, 0, 0.0, 0.0, 0.0);
        let g = s.guid();
        let bar = s.e(&format!("IFCREINFORCINGBAR('{g}',$,'Bar {i}',$,$,#{pl},#{pds},$,$,0.016,$,1.2,.MAIN.,$)"));
        bar_ids.push(bar);
    }
    contained[0].extend(bar_ids);

    for (st, list) in contained.iter().enumerate() {
        let items: Vec<String> = list.iter().map(|x| format!("#{x}")).collect();
        let g = s.guid();
        s.e(&format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{g}',$,$,$,({}),#{})", items.join(","), storeys[st].0));
    }
    s.out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s.out
}

fn call_ok(req: Value) -> Value {
    let (st, body) = call(&req.to_string(), true);
    let v: Value = serde_json::from_str(&body).unwrap_or_else(|e| panic!("not JSON ({e}): {}", &body[..body.len().min(300)]));
    assert_eq!(st, 200, "{req} -> {}", &body[..body.len().min(600)]);
    v["data"].clone()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sikkatu-heavy-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// Opens `text` as a model and returns the classes of its products with how many have triangles.
fn classes_with_meshes(name: &str, text: &str) -> (BTreeMap<String, (usize, usize)>, Value) {
    let p = scratch(name);
    std::fs::write(&p, text).unwrap();
    let s = call_ok(json!({"op":"open","path":p.to_str().unwrap()}))["session"].as_u64().unwrap();
    let rep = call_ok(json!({"op":"mesh_report","session":s}));
    let mut by: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for it in rep["products"].as_array().unwrap() {
        let class = it["class"].as_str().unwrap_or("?").to_string();
        let e = by.entry(class).or_default();
        e.0 += 1;
        if it["status"] == "ok" {
            e.1 += 1;
        }
    }
    call_ok(json!({"op":"close","session":s}));
    let _ = std::fs::remove_file(&p);
    (by, rep)
}

#[test]
fn every_class_of_the_heavy_house_gets_a_mesh_in_both_variants() {
    for (mapped, name) in [(false, "own.ifc"), (true, "mapped.ifc")] {
        let (by, rep) = classes_with_meshes(name, &heavy_house(150, mapped));
        for (class, want) in [("IfcWall", 8), ("IfcSlab", 2), ("IfcColumn", 6), ("IfcPile", 6), ("IfcFooting", 1), ("IfcReinforcingBar", 150)] {
            let (n, ok) = by.get(class).copied().unwrap_or((0, 0));
            assert_eq!((n, ok), (want, want), "{class} ({name}): {by:?}\n{}", rep["failures_by_reason"]);
        }
        assert_eq!(rep["totals"]["failed"], 0, "{name}: {}", rep["failures_by_reason"]);
    }
}

#[test]
fn bent_bars_get_a_mesh_in_both_variants() {
    for (mapped, name) in [(false, "bent_own.ifc"), (true, "bent_mapped.ifc")] {
        let (by, rep) = classes_with_meshes(name, &heavy_house_with(60, mapped, true));
        let (n, ok) = by.get("IfcReinforcingBar").copied().unwrap_or((0, 0));
        assert_eq!((n, ok), (60, 60), "{name}: {by:?}\n{}", rep["failures_by_reason"]);
    }
}

#[test]
#[ignore]
fn write_heavy_files() {
    let dir = PathBuf::from(std::env::var("HEAVY_OUT").expect("HEAVY_OUT=<directory>"));
    std::fs::create_dir_all(&dir).unwrap();
    for (mapped, bent, name) in [
        (false, false, "heavy_5000_own.ifc"),
        (true, false, "heavy_5000_mapped.ifc"),
        (false, true, "heavy_5000_bent_own.ifc"),
        (true, true, "heavy_5000_bent_mapped.ifc"),
    ] {
        let text = heavy_house_with(5000, mapped, bent);
        std::fs::write(dir.join(name), &text).unwrap();
        eprintln!("{name}: {} bytes", text.len());
    }
}
