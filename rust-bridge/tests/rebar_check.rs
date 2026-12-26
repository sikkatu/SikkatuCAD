// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `rebar_check`: a frame whose reinforcement is right has no finding, and for every code there is the same frame spoilt in one
//! place, where that code alone is found.
use std::fmt::Write as _;

use cadbridge::api_global;
use serde_json::{json, Value};

type P = [f64; 3];

#[derive(Clone)]
struct Bar {
    host: Option<&'static str>,
    axis: Vec<P>,
    d: f64,
    fillet: Option<f64>,
    mark: Option<&'static str>,
    /// What the test calls it.
    row: &'static str,
}

/// Three columns, a beam over them and a slab on the beam, in metres.
#[derive(Clone)]
struct Frame {
    cast: Vec<(&'static str, &'static str, P, P)>,
    bars: Vec<Bar>,
    opening: Option<(P, P)>,
    pipe: Option<(P, f64, f64)>,
    steel: &'static str,
}

const SLAB: (f64, f64) = (3.0, 3.2);

fn frame() -> Frame {
    let mut f = Frame {
        cast: vec![("IFCSLAB", "Slab", [-0.2, -1.5, SLAB.0], [6.2, 1.5, SLAB.1]), ("IFCBEAM", "Beam", [-0.2, -0.15, 2.5], [6.2, 0.15, 3.0])],
        bars: Vec::new(), opening: None, pipe: None, steel: "A500C",
    };
    let mut bar = |host, row, d: f64, axis: Vec<P>| f.bars.push(Bar { host: Some(host), axis, d, fillet: None, mark: None, row });
    for (name, x) in [("K1", 0.0), ("K2", 3.0), ("K3", 6.0)] {
        f.cast.push(("IFCCOLUMN", name, [x - 0.2, -0.2, 0.0], [x + 0.2, 0.2, 2.5]));
        for (a, b) in [(-0.164, -0.164), (0.164, -0.164), (0.164, 0.164), (-0.164, 0.164)] {
            bar(name, "column", 0.016, vec![[x + a, b, 0.02], [x + a, b, 2.48]]);
        }
        for k in 0..13 {
            let (z, t) = (0.05 + 0.2 * k as f64, 0.176);
            bar(name, "column tie", 0.008, vec![[x - t, -t, z], [x + t, -t, z], [x + t, t, z], [x - t, t, z], [x - t, -t, z]]);
        }
    }
    for y in [-0.114, 0.114] {
        bar("Beam", "beam lower", 0.016, vec![[-0.17, y, 2.536], [6.17, y, 2.536]]);
        bar("Beam", "beam upper", 0.016, vec![[-0.17, y, 2.964], [6.17, y, 2.964]]);
    }
    for y in [-0.05, 0.05] {
        bar("Beam", "beam support", 0.016, vec![[2.0, y, 2.964], [4.0, y, 2.964]]);
    }
    for k in 0..32 {
        let (x, y, z, w) = (-0.1 + 0.2 * k as f64, 0.126, 2.524, 2.976);
        bar("Beam", "beam tie", 0.008, vec![[x, -y, z], [x, y, z], [x, y, w], [x, -y, w], [x, -y, z]]);
    }
    for k in 0..15 {
        let y = -1.4 + 0.2 * k as f64;
        bar("Slab", "lower x", 0.01, vec![[-0.17, y, 3.025], [6.17, y, 3.025]]);
        bar("Slab", "upper x", 0.01, vec![[-0.17, y, 3.175], [6.17, y, 3.175]]);
    }
    for k in 0..32 {
        let x = -0.1 + 0.2 * k as f64;
        bar("Slab", "lower y", 0.01, vec![[x, -1.47, 3.035], [x, 1.47, 3.035]]);
        bar("Slab", "upper y", 0.01, vec![[x, -1.47, 3.165], [x, 1.47, 3.165]]);
    }
    f
}

impl Frame {
    fn row(&mut self, name: &str) -> Vec<&mut Bar> {
        self.bars.iter_mut().filter(|b| b.row == name).collect()
    }

    fn drop_one(&mut self, name: &str, n: usize) {
        let at = self.bars.iter().enumerate().filter(|b| b.1.row == name).nth(n).expect("there is such a bar").0;
        self.bars.remove(at);
    }

    fn add(&mut self, host: Option<&'static str>, d: f64, axis: Vec<P>) -> &mut Bar {
        self.bars.push(Bar { host, axis, d, fillet: None, mark: None, row: "added" });
        self.bars.last_mut().unwrap()
    }

    fn ifc(&self) -> String {
        let mut s = String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
             #1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#2,$);\n\
             #4=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#5=IFCUNITASSIGNMENT((#4));\n#6=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#5);\n\
             #7=IFCLOCALPLACEMENT($,#2);\n#8=IFCBUILDINGSTOREY('0000000000000000000002',$,'Level 1',$,$,#7,$,$,.ELEMENT.,0.);\n\
             #9=IFCRELAGGREGATES('0000000000000000000003',$,$,$,#6,(#8));\n#10=IFCMATERIAL('Concrete B25',$,$);\n",
        );
        let mut n = 10;
        let mut put = |s: &mut String, text: String| { n += 1; writeln!(s, "#{n}={text};").unwrap(); n };
        let point = |p: &P| format!("({:.6},{:.6},{:.6})", p[0], p[1], p[2]);
        let id = |k: usize| format!("1{k:021}");
        let mut solid = |s: &mut String, lo: &P, hi: &P, round: Option<f64>| {
            let at = put(s, format!("IFCCARTESIANPOINT({})", point(&[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]])));
            let axes = put(s, format!("IFCAXIS2PLACEMENT3D(#{at},$,$)"));
            let place = put(s, format!("IFCLOCALPLACEMENT($,#{axes})"));
            let profile = match round {
                Some(d) => put(s, format!("IFCCIRCLEPROFILEDEF(.AREA.,$,$,{:.6})", d / 2.0)),
                None => put(s, format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:.6},{:.6})", hi[0] - lo[0], hi[1] - lo[1])),
            };
            let up = put(s, "IFCDIRECTION((0.,0.,1.))".into());
            let body = put(s, format!("IFCEXTRUDEDAREASOLID(#{profile},#2,#{up},{:.6})", hi[2] - lo[2]));
            let shape = put(s, format!("IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#{body}))"));
            (place, put(s, format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))")))
        };
        let mut lines: Vec<String> = Vec::new();
        let mut k = 0;
        let mut guid = || { k += 1; id(k) };
        let mut hosts = Vec::new();
        for (class, name, lo, hi) in &self.cast {
            let (place, shape) = solid(&mut s, lo, hi, None);
            lines.push(format!("{class}('{}',$,'{name}',$,$,#{place},#{shape},$,$)", guid()));
            hosts.push((*name, lines.len() - 1));
        }
        let extra = [self.opening.map(|(lo, hi)| ("IFCOPENINGELEMENT", lo, hi, None)), self.pipe.map(|(p, h, d)| ("IFCPIPESEGMENT", p, [p[0], p[1], p[2] + h], Some(d)))];
        for (class, lo, hi, round) in extra.into_iter().flatten() {
            let (place, shape) = solid(&mut s, &lo, &hi, round);
            lines.push(format!("{class}('{}',$,'{class}',$,$,#{place},#{shape},$,$)", guid()));
        }
        let casts = lines.len();
        // what the closures above count is done: the rest is numbered after it
        let mut n = s.matches("\n#").count();
        let mut put = |s: &mut String, text: String| { n += 1; writeln!(s, "#{n}={text};").unwrap(); n };
        let cast_ids: Vec<usize> = lines.iter().map(|l| put(&mut s, l.clone())).collect();
        put(&mut s, format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,({}),#8)", id(100_001), cast_ids[..self.cast.len()].iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")));
        put(&mut s, format!("IFCRELASSOCIATESMATERIAL('{}',$,$,$,({}),#10)", id(100_002), cast_ids[..self.cast.len()].iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")));
        if self.opening.is_some() {
            put(&mut s, format!("IFCRELVOIDSELEMENT('{}',$,$,$,#{},#{})", id(100_003), cast_ids[0], cast_ids[self.cast.len()]));
        }
        assert!(casts >= self.cast.len());
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); hosts.len()];
        for (i, b) in self.bars.iter().enumerate() {
            let points: Vec<usize> = b.axis.iter().map(|p| put(&mut s, format!("IFCCARTESIANPOINT({})", point(p)))).collect();
            let line = put(&mut s, format!("IFCPOLYLINE(({}))", points.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")));
            let r = b.d / 2.0;
            let disk = match b.fillet {
                Some(f) => put(&mut s, format!("IFCSWEPTDISKSOLIDPOLYGONAL(#{line},{r:.6},$,$,$,{f:.6})")),
                None => put(&mut s, format!("IFCSWEPTDISKSOLID(#{line},{r:.6},$,$,$)")),
            };
            let shape = put(&mut s, format!("IFCSHAPEREPRESENTATION(#3,'Body','AdvancedSweptSolid',(#{disk}))"));
            let body = put(&mut s, format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))"));
            let bar = put(&mut s, format!("IFCREINFORCINGBAR('{}',$,'{} {i}',$,$,#7,#{body},$,'{}',{:.6},$,$,$,$)", id(1000 + i), b.row, self.steel, b.d));
            if let Some(m) = b.mark {
                let p = put(&mut s, format!("IFCPROPERTYSINGLEVALUE('Position',$,IFCLABEL('{m}'),$)"));
                let set = put(&mut s, format!("IFCPROPERTYSET('{}',$,'SKT_Rebar',$,(#{p}))", id(200_000 + i)));
                put(&mut s, format!("IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#{bar}),#{set})", id(300_000 + i)));
            }
            if let Some(h) = b.host {
                of[hosts.iter().position(|x| x.0 == h).unwrap()].push(bar);
            }
        }
        for (k, list) in of.iter().enumerate().filter(|x| !x.1.is_empty()) {
            put(&mut s, format!("IFCRELAGGREGATES('{}',$,$,$,#{},({}))", id(400_000 + k), cast_ids[k], list.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")));
        }
        s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        s
    }

    fn check(&self, mut request: Value) -> Value {
        let path = std::env::temp_dir().join(format!("rebar_check_{}_{:?}.ifc", std::process::id(), std::thread::current().id()));
        std::fs::write(&path, self.ifc()).unwrap();
        request["op"] = request.get("op").cloned().unwrap_or(json!("rebar_check"));
        request["path"] = json!(path);
        let (_, out) = api_global::call(&request.to_string(), true);
        let _ = std::fs::remove_file(&path);
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
        assert_eq!(v["ok"], true, "{out}");
        v["data"].clone()
    }
}

/// The codes that are found, by the numbers of SP 63.
fn codes(f: &Frame) -> Vec<String> {
    let r = f.check(json!({"norm": "sp63"}));
    let mut c: Vec<String> = r["counts"].as_object().unwrap().keys().cloned().collect();
    c.sort();
    assert!(!r["findings"].to_string().contains("null,null"), "{r}");
    if c.len() > 1 {
        eprintln!("{:#}", r["findings"]);
    }
    c
}

/// The frame spoilt in one place, and the one finding.
fn spoilt(code: &str, how: impl Fn(&mut Frame)) -> Value {
    let mut f = frame();
    how(&mut f);
    assert_eq!(codes(&f), [code], "only {code}");
    let r = f.check(json!({"norm": "sp63"}));
    assert_eq!(r["findings"].as_array().unwrap().len(), 1, "one place: {:#}", r["findings"]);
    r["findings"][0].clone()
}

#[test]
fn a_frame_that_is_right_has_no_finding() {
    let f = frame();
    assert_eq!(codes(&f), [""; 0]);
    let r = f.check(json!({}));
    assert_eq!((&r["norm"], &r["errors"], r["checked"]["bars"].as_u64().unwrap() as usize), (&Value::Null, &json!(0), f.bars.len()));
    assert!(r["note"].as_str().unwrap().contains("country"), "it says that no code was asked for: {r}");
    assert!(r["skipped"].as_array().unwrap().contains(&json!("cover")));
}

#[test]
fn bars_in_one_place_are_found_and_the_shift_frees_them() {
    // 5 mm too low: it lies in all the bars that it crosses
    let deep = |f: &mut Frame, by: f64| f.row("upper y")[7].axis.iter_mut().for_each(|p| p[2] += by);
    let x = spoilt("joint", |f| deep(f, 0.005));
    assert_eq!((&x["count"], &x["of"], &x["has"], &x["needs"]), (&json!(15), &json!(["upper", "upper"]), &json!(5.0), &json!(10.8)), "{x}");
    assert_eq!(x["msg"], "Slab: upper bars run into upper bars, 15 places, by up to 6 mm; free when the upper bars move 5.0 mm down");
    let mut f = frame();
    deep(&mut f, 0.005);
    deep(&mut f, x["move"]["vector"][2].as_f64().unwrap());
    assert_eq!(codes(&f), [""; 0], "the shift that it tells frees it");
    // twice the same bar
    let x = spoilt("joint", |f| { let b = f.row("beam lower")[0].clone(); f.bars.push(b) });
    assert_eq!((&x["twice"], &x["move"]), (&json!(true), &Value::Null), "{x}");
}

#[test]
fn bars_through_openings_and_pipes_are_found() {
    let x = spoilt("opening", |f| f.opening = Some(([3.025, 0.325, 2.95], [3.175, 0.475, 3.25])));
    // two layers each way
    assert_eq!((&x["count"], &x["bars"], &x["hosts"][0]["name"]), (&json!(4), &json!(4), &json!("Slab")), "{x}");
    let x = spoilt("opening", |f| f.pipe = Some(([3.1, 0.5, 2.9], 0.6, 0.05)));
    assert_eq!((&x["count"], &x["of"]), (&json!(2), &json!(["pipe"])), "{x}");
    // beside the bars it is in nobody's way
    let mut f = frame();
    f.pipe = Some(([3.0, 0.5, 2.9], 0.6, 0.05));
    assert_eq!(codes(&f), [""; 0]);
}

#[test]
fn bars_out_of_the_concrete_are_found_and_starters_are_not() {
    let x = spoilt("outside", |f| f.row("lower x")[3].axis[1][0] = 6.25);
    assert_eq!((&x["count"], &x["needs"]), (&json!(1), &json!(50.0)), "{x}");
    // 40 diameters over the slab: they wait for the next column
    let mut f = frame();
    f.add(Some("Slab"), 0.016, vec![[3.0, 0.7, 3.05], [3.0, 0.7, 3.84]]);
    assert_eq!((codes(&f), f.check(json!({}))["starters"].as_u64()), (vec![], Some(1)));
    let x = spoilt("loose", |f| { f.add(None, 0.012, vec![[0.0, 5.0, 0.0], [3.0, 5.0, 0.0]]); });
    assert_eq!(x["severity"], "info");
}

#[test]
fn bars_that_nobody_can_buy_or_bend_are_found() {
    let r = frame().check(json!({"stock": 6.3}));
    assert_eq!(r["counts"], json!({"long": {"findings": 2, "places": 34}}), "the bars of 6.34 m, 16 and 10 mm thick");
    assert_eq!(r["errors"], 2);
    let x = spoilt("bend", |f| f.add(Some("Slab"), 0.01, vec![[1.0, 1.05, 3.1], [1.6, 1.05, 3.1], [1.6, 1.35, 3.1]]).fillet = Some(0.015));
    assert_eq!((&x["has"], &x["needs"], &x["clause"]["clause"]), (&json!(20.0), &json!(50.0), &json!("10.3.33")), "{x}");
    let mut f = frame();
    f.add(Some("Slab"), 0.01, vec![[1.0, 1.05, 3.1], [1.6, 1.05, 3.1], [1.6, 1.35, 3.1]]).fillet = Some(0.03);
    assert_eq!(codes(&f), [""; 0], "round the mandrel of the code it is right");
}

#[test]
fn bars_that_do_not_hold_are_found() {
    let two = |f: &mut Frame, lap: f64| {
        f.row("lower x")[9].axis = vec![[-0.17, 0.4, 3.025], [3.0 + lap / 2.0, 0.4, 3.025]];
        f.add(Some("Slab"), 0.01, vec![[3.0 - lap / 2.0, 0.41, 3.025], [6.17, 0.41, 3.025]]);
    };
    let x = spoilt("lap", |f| two(f, 0.15));
    // 250 mm at least, and 20 diameters are 200
    assert_eq!((&x["has"], &x["needs"], &x["share"]), (&json!(150.0), &json!(250.0), &json!(7.0)), "{x}");
    let mut f = frame();
    two(&mut f, 0.45);
    assert_eq!(codes(&f), [""; 0]);
    let x = spoilt("reach", |f| f.row("beam support").into_iter().for_each(|b| (b.axis[0][0], b.axis[1][0]) = (2.5, 3.5)));
    // 435 * 16 / (4 * 2.5 * 1.05)
    assert_eq!((&x["has"], &x["needs"], &x["bars"]), (&json!(300.0), &json!(663.0), &json!(2)), "{x}");
    let x = spoilt("short", |f| { f.add(Some("Slab"), 0.01, vec![[1.0, 1.05, 3.1], [1.15, 1.05, 3.1]]); });
    assert_eq!((&x["has"], &x["needs"]), (&json!(150.0), &json!(200.0)), "{x}");
}

#[test]
fn what_a_code_asks_of_a_layer_is_judged() {
    let x = spoilt("cover", |f| f.row("lower x")[4].axis.iter_mut().for_each(|p| p[2] = 3.015));
    assert_eq!((&x["has"], &x["needs"], &x["clause"]), (&json!(10.0), &json!(20.0), &json!({"doc": "СП 63.13330.2018", "clause": "10.3.2, таблица 10.1"})), "{x}");
    let x = spoilt("gap", |f| { f.add(Some("Slab"), 0.01, vec![[-0.17, 0.42, 3.025], [6.17, 0.42, 3.025]]); });
    assert_eq!((&x["has"], &x["needs"]), (&json!(10.0), &json!(25.0)), "{x}");
    let x = spoilt("far", |f| f.drop_one("lower y", 12));
    assert_eq!((&x["has"], &x["needs"]), (&json!(400.0), &json!(300.0)), "{x}");
    let x = spoilt("step", |f| f.drop_one("beam tie", 8));
    assert_eq!((&x["has"], &x["needs"]), (&json!(400.0), &json!(348.0)), "three quarters of 464 mm: {x}");
    let x = spoilt("least", |f| f.row("lower y").into_iter().for_each(|b| b.d = 0.006));
    assert_eq!((&x["has"], &x["needs"], &x["unit"]), (&json!(0.086), &json!(0.1), &json!("%")), "{x}");
    let x = spoilt("thin", |f| f.row("beam tie").into_iter().for_each(|b| b.d = 0.005));
    assert_eq!((&x["has"], &x["needs"], &x["count"]), (&json!(5.0), &json!(6.0), &json!(32)), "{x}");
    let x = spoilt("position", |f| {
        f.row("lower x")[2].mark = Some("7");
        f.row("lower y")[2].mark = Some("7");
    });
    assert_eq!((&x["mark"], &x["bars"]), (&json!("7"), &json!(2)), "{x}");
    // one opening in a net is no hole in it
    let mut f = frame();
    f.opening = Some(([2.35, -0.95, 2.95], [2.75, -0.65, 3.25]));
    f.bars.retain(|b| !(b.row.ends_with(" y") && b.host == Some("Slab") && [2.5, 2.7].iter().any(|x| (b.axis[0][0] - x).abs() < 0.01)));
    let found = codes(&f);
    assert!(!found.contains(&"outside".to_string()), "{found:?}");
}

#[test]
fn a_request_can_ask_for_less() {
    let mut f = frame();
    f.row("lower x")[4].axis.iter_mut().for_each(|p| p[2] = 3.015);
    f.drop_one("beam tie", 8);
    let all = f.check(json!({"norm": "sp63"}));
    assert_eq!(all["findings_total"], 2);
    let one = f.check(json!({"norm": "sp63", "codes": ["step"]}));
    assert_eq!((&one["findings_total"], &one["findings"][0]["code"]), (&json!(1), &json!("step")));
    let slab = all["findings"][0]["hosts"][0]["guid"].clone();
    let one = f.check(json!({"norm": "sp63", "guids": [slab]}));
    assert_eq!((&one["findings_total"], &one["findings"][0]["code"]), (&json!(1), &json!("cover")));
    // in the open more concrete is needed, and all the bars have too little
    assert_eq!(f.check(json!({"norm": "sp63", "codes": ["cover"], "environment": "outdoor", "guids": [slab]}))["findings"][0]["needs"], 30.0);
}

#[test]
fn the_check_of_a_model_has_the_findings_among_its_own() {
    let mut f = frame();
    f.row("lower x")[4].axis.iter_mut().for_each(|p| p[2] = 3.015);
    f.row("lower x")[3].axis[1][0] = 6.25;
    let list = |r: &Value| r["findings"].as_array().unwrap().iter().filter(|x| x.get("hosts").is_some()).map(|x| x["code"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let r = f.check(json!({"op": "model_check"}));
    assert_eq!((list(&r), &r["counts"]["outside"], &r["rebar"]["norm"]), (vec!["outside".to_string()], &json!(1), &Value::Null), "{r}");
    let r = f.check(json!({"op": "model_check", "norm": "sp63"}));
    assert_eq!((list(&r), &r["rebar"]["checked"]["bars"]), (vec!["outside".to_string(), "cover".to_string()], &json!(f.bars.len())));
    assert_eq!(r["findings"].as_array().unwrap().iter().find(|x| x["code"] == "cover").unwrap()["clause"]["doc"], "СП 63.13330.2018");
    let r = f.check(json!({"op": "model_check", "norm": "sp63", "codes": ["cover"]}));
    assert_eq!((r["findings"].as_array().unwrap().len(), &r["warnings"], &r["errors"]), (1, &json!(1), &json!(0)));
    let r = f.check(json!({"op": "model_check", "rebar": false}));
    assert_eq!((list(&r).len(), &r["rebar"]), (0, &Value::Null));
}
