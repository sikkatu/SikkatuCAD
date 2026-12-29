// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A small frame with its reinforcement, written as a model by the tests themselves: three columns, a beam and a slab.
#![allow(dead_code)]
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard};

use cadbridge::api_global;
use serde_json::{json, Value};

pub type P = [f64; 3];

/// The turn of a test that opens models. No more than four of them may be open at a time, and the tests of a file run side
/// by side, as many as the machine has cores.
pub fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Bar {
    pub host: Option<&'static str>,
    pub axis: Vec<P>,
    pub d: f64,
    pub fillet: Option<f64>,
    pub mark: Option<&'static str>,
    /// What the test calls it.
    pub row: &'static str,
}

/// Three columns, a beam over them and a slab on the beam, in metres.
#[derive(Clone)]
pub struct Frame {
    pub cast: Vec<(&'static str, &'static str, P, P)>,
    pub bars: Vec<Bar>,
    pub opening: Option<(P, P)>,
    pub pipe: Option<(P, f64, f64)>,
    pub steel: &'static str,
    /// The name, the description and the category of the concrete, as the file writes them.
    pub concrete: &'static str,
}

pub const CONCRETE: &str = "'Concrete B25',$,$";
const SLAB: (f64, f64) = (3.0, 3.2);

pub fn frame() -> Frame {
    let mut f = Frame {
        cast: vec![("IFCSLAB", "Slab", [-0.2, -1.5, SLAB.0], [6.2, 1.5, SLAB.1]), ("IFCBEAM", "Beam", [-0.2, -0.15, 2.5], [6.2, 0.15, 3.0])],
        bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: CONCRETE,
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
    pub fn row(&mut self, name: &str) -> Vec<&mut Bar> {
        self.bars.iter_mut().filter(|b| b.row == name).collect()
    }

    pub fn drop_one(&mut self, name: &str, n: usize) {
        let at = self.bars.iter().enumerate().filter(|b| b.1.row == name).nth(n).expect("there is such a bar").0;
        self.bars.remove(at);
    }

    pub fn add(&mut self, host: Option<&'static str>, d: f64, axis: Vec<P>) -> &mut Bar {
        self.bars.push(Bar { host, axis, d, fillet: None, mark: None, row: "added" });
        self.bars.last_mut().unwrap()
    }

    pub fn ifc(&self) -> String {
        let mut s = String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
             #1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#2,$);\n\
             #4=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#5=IFCUNITASSIGNMENT((#4));\n#6=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#5);\n\
             #7=IFCLOCALPLACEMENT($,#2);\n#8=IFCBUILDINGSTOREY('0000000000000000000002',$,'Level 1',$,$,#7,$,$,.ELEMENT.,0.);\n\
             #9=IFCRELAGGREGATES('0000000000000000000003',$,$,$,#6,(#8));\n",
        );
        writeln!(s, "#10=IFCMATERIAL({});", self.concrete).unwrap();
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

    pub fn check(&self, mut request: Value) -> Value {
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
