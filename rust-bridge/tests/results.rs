// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The results of the calculation of a house, as SIKKATU writes them beside its model: `results`, and `results` of `view`
// and `show`.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, call_bytes, set_dir};
use cadbridge::view::unpack;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-results-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op": "close_all"}));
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

fn no(req: Value) -> String {
    let (s, v) = ask(&req);
    assert_ne!(s, 200, "{req} -> {v}");
    v["error"]["reason"].as_str().unwrap_or_else(|| panic!("{v}")).to_string()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn text() -> String {
    std::fs::read_to_string(fixture("sikkatu-house-b.results.json")).unwrap()
}

fn open(path: &Path) -> u64 {
    ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap()
}

fn house() -> u64 {
    open(&fixture("sikkatu-house-b.ifc"))
}

fn results(s: u64, more: Value) -> Value {
    let mut q = json!({"op": "results", "session": s});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ok(q)
}

fn near(v: &Value, wanted: f64, by: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() <= by, "{v} is not {wanted}");
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|x| x.as_f64().unwrap()).collect()
}

/// The file itself, to reckon what has to come out.
struct File(Value);

impl File {
    fn read() -> File {
        File(serde_json::from_str(&text()).unwrap())
    }

    fn list(&self, key: &str) -> &Vec<Value> {
        self.0[key].as_array().unwrap()
    }

    /// The GlobalId of the part with this id: `bem-14`.
    fn guid(&self, id: &str) -> String {
        self.0["elements"].as_object().unwrap().iter().find(|e| e.1["id"] == id).unwrap().0.clone()
    }

    fn of(&self, list: &str, id: &str) -> &Value {
        let g = self.guid(id);
        self.list(list).iter().find(|b| b["on"] == g).unwrap()
    }

    fn factors(&self, id: &str) -> Vec<f64> {
        numbers(&self.list("combinations").iter().find(|c| c["id"] == id).unwrap()["factors"])
    }

    fn storey(&self, guid: &Value) -> &Value {
        &self.0["elements"][guid.as_str().unwrap()]["storey"]
    }

    /// A force under a combination, place by place.
    fn under(&self, force: &Value, factors: &[f64]) -> Vec<f64> {
        let cases: Vec<Vec<f64>> = force["cases"].as_array().unwrap().iter().map(numbers).collect();
        (0..cases[0].len()).map(|i| cases.iter().zip(factors).map(|(c, k)| c[i] * k).sum()).collect()
    }

    /// The places of a bar whose numbers count, as the file has them: at the faces of its supports and between them.
    fn counting(&self, bar: &Value) -> Vec<usize> {
        let (at, free) = (numbers(&bar["at_mm"]), numbers(&bar["free_mm"][0]));
        (0..at.len()).filter(|i| at[*i] >= free[0] && at[*i] <= free[1]).collect()
    }

    /// So far down goes the lowest place of the house, mm.
    fn lowest(&self, factors: &[f64]) -> f64 {
        let down = |x: &Value| -> Vec<f64> {
            let cases = x["shift_mm"].as_array().unwrap();
            (0..cases[0].as_array().unwrap().len()).map(|i| -cases.iter().zip(factors).map(|(c, k)| c[i][2].as_f64().unwrap() * k).sum::<f64>()).collect()
        };
        self.list("bars").iter().chain(self.list("slabs")).flat_map(down).fold(0.0, f64::max)
    }
}

/// The JSON and the bytes of a binary call.
fn bundle(q: Value) -> (Value, Vec<u8>) {
    let b = call_bytes(&q.to_string(), true);
    let parts = unpack(&b).unwrap();
    assert!(parts.len() > 1, "{q}: {}", ask(&q).1);
    (serde_json::from_slice(parts[0]).unwrap(), parts[1].to_vec())
}

struct Vertex {
    at: [f64; 3],
    id: u32,
    rgb: [u8; 3],
    along: f32,
}

/// A layer as the app reads it.
struct Sent {
    solids: Vec<Vertex>,
    veils: Vec<Vertex>,
}

fn sent(s: u64, more: Value) -> (Value, Sent) {
    let mut q = json!({"op": "results", "session": s, "bundle": true});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let (meta, b) = bundle(q);
    assert_eq!(&b[..4], b"SKLY");
    let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let real = |i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (n, m, l, stride) = (word(8) as usize, word(12) as usize, word(16) as usize, word(20) as usize);
    assert_eq!((word(4), b.len()), (1, 48 + (n + m + l) * stride));
    let centre = [24, 32, 40].map(|i| f64::from_le_bytes(b[i..i + 8].try_into().unwrap()));
    let vertex = |i: usize| {
        let p = 48 + i * stride;
        Vertex { at: [0, 1, 2].map(|k| centre[k] + f64::from(real(p + 4 * k))), id: word(p + 12), rgb: [b[p + 16], b[p + 17], b[p + 18]], along: real(p + 20) }
    };
    (meta, Sent { solids: (0..n).map(vertex).collect(), veils: (n..n + m).map(vertex).collect() })
}

/// The parts that a picture has something of.
fn parts_of(d: &Value) -> BTreeSet<&str> {
    d["items"].as_array().unwrap().iter().map(|i| i["guid"].as_str().unwrap()).collect()
}

fn label<'a>(d: &'a Value, guid: &str) -> Vec<&'a Value> {
    d["labels"].as_array().unwrap().iter().filter(|l| l["guid"] == guid).collect()
}

#[test]
fn the_file_beside_the_model_is_read_and_says_what_is_nearest_to_its_limit() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let d = results(s, json!({}));
    assert_eq!((&d["model"], &d["file"], &d["missing"]), (&json!("same"), &json!("sikkatu-house-b.results.json"), &json!([])), "{d}");
    assert_eq!((&d["columns"], &d["beams"], &d["slabs"], &d["piles"], &d["elements"]), (&json!(19), &json!(58), &json!(12), &json!(19), &json!(108)));
    // what the calculation shows, in the words of the file and by its order: what is bad stands first
    let said = d["summary"].as_array().unwrap();
    assert_eq!((said.len(), &said[0]["bad"], &said[0]["on"], &said[1]["on"]), (3, &json!(true), &json!(f.guid("pil-1")), &Value::Null));
    assert_eq!(said[2]["text"], f.0["summary"][2]["text"]);
    // what the numbers do not say goes with them, as it is in the file
    assert_eq!(d["notes"], f.0["notes"]);
    let checks = d["checks"].as_array().unwrap();
    assert_eq!(checks.len(), f.0["elements"].as_object().unwrap().values().map(|e| e["checks"].as_array().unwrap().len()).sum::<usize>());
    assert_eq!((&checks[0]["name"], &checks[0]["share"], &checks[0]["check"], &checks[0]["axes"]), (&json!("pil-1"), &json!(1.04), &json!("Нагрузка на сваю"), &json!("1/А")));
    assert!(checks.windows(2).all(|w| w[0]["share"].as_f64() >= w[1]["share"].as_f64()));
    assert_eq!(d["most"]["pile"], 1.04);
    near(&d["most"]["sag"], 5.1 / 18.0, 0.001);
    assert_eq!(d["unchecked"], 20, "the columns and the raft");
    // what norms reckon sags by, and what there is to look at apart
    assert_eq!((&d["shape_by"], &d["combinations"][3]["name"]), (&json!("cmb-4"), &f.list("combinations")[3]["name"]));
    let parts: Vec<(&str, u64, u64)> = d["parts"].as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap_or_else(|| p["key"].as_str().unwrap()), p["bars"].as_u64().unwrap(), p["slabs"].as_u64().unwrap())).collect();
    assert_eq!(parts, [("base", 0, 1), ("Этаж 1", 19, 0), ("Этаж 2", 29, 11), ("roof", 29, 0)]);
    assert_eq!(d["what"], json!(["moment", "shear", "axial", "moment_x", "moment_y", "moment_xy"]));
}

#[test]
fn a_table_has_every_part_with_its_ends() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    assert_eq!(results(s, json!({}))["table"], Value::Null, "only when it is asked for");
    let t = results(s, json!({"all": true}))["table"].clone();
    for k in ["bars", "slabs", "piles"] {
        assert_eq!(t[k].as_array().unwrap().len(), f.list(k).len(), "{k}");
    }
    let beam = t["bars"].as_array().unwrap().iter().find(|b| b["name"] == "bem-14").unwrap();
    let own = f.of("bars", "bem-14")["forces"][0].clone();
    assert_eq!((&beam["forces"][0]["most"], &beam["forces"][0]["least"]), (&own["peaks"][0]["value"], &own["peaks"][1]["value"]));
    assert_eq!((&beam["length_mm"], &beam["storey"]), (&json!(3600.0), f.storey(&beam["guid"])));
    // the columns first, by their axes; the piles as people count
    assert_eq!((&t["bars"][0]["class"], &t["bars"][0]["axes"], &t["piles"][0]["name"]), (&json!("IfcColumn"), &json!("1/А"), &json!("pil-1")));
    assert_eq!((t["piles"][0]["kn"].as_array().unwrap().len(), &t["piles"][1]["name"]), (5, &json!("pil-2")));
    assert_eq!(t["slabs"][11]["role"], "raft");
}

#[test]
fn a_part_is_coloured_by_how_much_of_its_limit_it_has_used() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let (d, layer) = sent(s, json!({"mode": "used"}));
    assert_eq!((&d["checked"], &d["unchecked"]), (&json!(88), &json!(20)));
    assert!(layer.solids.is_empty() && layer.veils.is_empty(), "the parts themselves have the colours");
    let pile = &label(&d, &f.guid("pil-1"))[0];
    assert_eq!((&pile["text"], &pile["share"]), (&json!("104 %"), &json!(1.04)));
    // what has not been compared with anything has no colour, and is not said to be good
    assert!(label(&d, &f.guid("col-1")).is_empty());
    let shown = d["paint"]["shown"].as_array().unwrap();
    assert_eq!(shown.iter().filter(|x| **x == 2).count(), 88);
    // a small share is no news
    assert!(d["labels"].as_array().unwrap().iter().all(|l| l["share"].as_f64().unwrap() >= 0.1));
    let (d, _) = sent(s, json!({"mode": "used", "storey": "base"}));
    assert_eq!((&d["checked"], &d["unchecked"]), (&json!(19), &json!(1)));
    assert_eq!(no(json!({"op": "results", "session": s, "mode": "used", "storey": "Этаж 1"})), "results_no_checks");
}

#[test]
fn the_house_goes_down_as_far_as_its_cases_together_say() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let (d, layer) = sent(s, json!({"mode": "shape"}));
    let calm = f.factors("cmb-4");
    assert_eq!((&d["combination"], &d["labels_are"]), (&json!("cmb-4"), &json!("sag")));
    let most = f.lowest(&calm);
    near(&d["most"], most, 0.02);
    let times = d["times"].as_f64().unwrap();
    assert!((0.5..1.3).contains(&(times * most / 1000.0)), "about a metre on the picture: ×{times}");
    // the lowest corner of the raft is drawn so much under where it is
    let raft = f.of("slabs", "ftg-1");
    let z = raft["points"][12][2].as_f64().unwrap() / 1000.0;
    let down = raft["shift_mm"].as_array().unwrap().iter().zip(&calm).map(|(c, k)| c[12][2].as_f64().unwrap() * k).sum::<f64>();
    let here = parts_of(&d).contains(raft["on"].as_str().unwrap()) && layer.solids.iter().any(|v| (v.at[2] - (z + down * times / 1000.0)).abs() < 0.002);
    assert!(here, "{z} {down}");
    // the words are the sags between supports, which have a limit, and not the way down
    let beam = f.guid("bem-14");
    let said = label(&d, &beam);
    assert_eq!((said.len(), &said[0]["text"]), (1, &json!("5,1 мм")));
    assert!(layer.solids.iter().all(|v| v.id > 0 && v.along == -1.0));

    // under another combination the checks are not of this picture: how far down each slab goes
    let (d, _) = sent(s, json!({"mode": "shape", "combination": "cmb-1", "times": 25, "storey": "Этаж 2"}));
    near(&d["most"], f.lowest(&f.factors("cmb-1")), 0.02);
    assert_eq!((&d["times"], &d["labels_are"], d["labels"].as_array().unwrap().len()), (&json!(25.0), &json!("down"), 11));
    let storey = d["items"].as_array().unwrap().iter().map(|i| f.storey(&i["guid"])).collect::<Vec<_>>();
    assert!(storey.windows(2).all(|w| w[0] == w[1]) && parts_of(&d).len() == 40, "{}", parts_of(&d).len());
    // people alone
    let (d, _) = sent(s, json!({"mode": "shape", "cases": ["lc-4"]}));
    assert_eq!((&d["factors"], &d["combination"], &d["labels_are"]), (&json!([0.0, 0.0, 0.0, 1.0, 0.0]), &Value::Null, &json!("down")));
    assert_eq!(no(json!({"op": "results", "session": s, "mode": "shape", "combination": "worst"})), "results_no_worst");
}

#[test]
fn forces_stand_on_the_side_that_the_file_says() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let beam = f.of("bars", "bem-14");
    let of = |b: &Value, what: &str| b["forces"].as_array().unwrap().iter().find(|x| x["what"] == what).unwrap().clone();
    let all = |k: &str| -> Vec<f64> {
        let own = |b: &Value| { let on = f.counting(b); b["forces"].as_array().unwrap().iter().filter(|x| x["what"] == "moment" && x["side"][2] != 0).flat_map(|x| { let v = numbers(&x[k]); on.iter().map(|i| v[*i]).collect::<Vec<_>>() }).collect::<Vec<_>>() };
        f.list("bars").iter().flat_map(own).collect()
    };
    let largest = all("most").into_iter().chain(all("least")).map(f64::abs).fold(0.0, f64::max);

    // at worst: the ends over all combinations, which no sum of the cases gives
    let (d, layer) = sent(s, json!({"mode": "bars", "kind": "beam"}));
    assert_eq!((&d["combination"], &d["what"], &d["unit"], &d["name"]), (&json!("worst"), &json!("moment"), &json!("kN·m"), &json!("Изгибающий момент")));
    near(&d["most"], largest, 0.01);
    let m = of(beam, "moment");
    let (hi, lo) = (m["peaks"][0]["value"].as_f64().unwrap(), m["peaks"][1]["value"].as_f64().unwrap());
    let told: Vec<f64> = label(&d, beam["on"].as_str().unwrap()).iter().map(|l| l["moment"].as_f64().unwrap()).collect();
    assert_eq!((told.len(), told[0], told[1]), (2, hi, lo), "{told:?}");
    assert!(hi > f.under(&m, &f.factors("cmb-1")).into_iter().fold(f64::MIN, f64::max) + 0.1);
    // what stretches the bottom hangs under the axis in one colour, the largest a metre and a quarter high
    let z = beam["points"][0][2].as_f64().unwrap() / 1000.0;
    let own: Vec<&Vertex> = layer.veils.iter().filter(|v| d["items"][v.id as usize - 1]["guid"] == beam["on"]).collect();
    let (low, high) = own.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v.at[2]), h.max(v.at[2])));
    let end = numbers(&m["least"]).into_iter().fold(f64::MAX, f64::min);
    assert!(end < lo - 0.5, "inside the column it is larger: {end} {lo}");
    assert!((low - (z - hi * 1.25 / largest)).abs() < 0.002 && (high - (z - end * 1.25 / largest)).abs() < 0.002, "{low} {high}");
    // what is inside the columns, 150 mm at each end, is pale
    let (from, to) = (beam["points"][0][0].as_f64().unwrap() / 1000.0, beam["points"][1][0].as_f64().unwrap() / 1000.0);
    let pale = |v: &Vertex| v.rgb.iter().all(|c| *c > 0xB0);
    for t in own.chunks(3) {
        let middle = t.iter().map(|v| v.at[0]).sum::<f64>() / 3.0;
        assert_eq!(t.iter().all(|v| pale(v)), middle < from + 0.15 || middle > to - 0.15, "{middle}");
        let side = t.iter().map(|v| v.at[2]).sum::<f64>() / 3.0 - z;
        assert!(pale(t[0]) || side.abs() < 0.0001 || (t[0].rgb == [0xF4, 0x72, 0x30]) == (side < 0.0), "{side}");
    }
    assert!(d["aside"].is_string());
    let bent = f.list("bars").iter().filter(|b| b["forces"].as_array().unwrap().iter().any(|x| x["what"] == "moment" && x["side"][2] != 0));
    assert_eq!(parts_of(&d).len(), bent.count(), "no column");

    // a combination: the sum of the cases with their factors, one line
    let (d, _) = sent(s, json!({"mode": "bars", "what": "shear", "kind": "beam", "storey": "Этаж 2", "combination": "cmb-3", "unit": "kN"}));
    let k = f.factors("cmb-3");
    let v = f.under(&of(beam, "shear"), &k);
    let v: Vec<f64> = f.counting(beam).iter().map(|i| v[*i]).collect();
    let told: Vec<f64> = label(&d, beam["on"].as_str().unwrap()).iter().map(|l| l["force"].as_f64().unwrap()).collect();
    near(&json!(told[0]), v.iter().copied().fold(f64::MIN, f64::max), 0.01);
    near(&json!(told[1]), v.iter().copied().fold(f64::MAX, f64::min), 0.01);
    assert!(label(&d, beam["on"].as_str().unwrap())[0]["text"].as_str().unwrap().ends_with(" кН"));
    // the scale is that of the house: another storey does not change it
    let (all_of, _) = sent(s, json!({"mode": "bars", "what": "shear", "kind": "beam", "combination": "cmb-3"}));
    assert_eq!(d["most"], all_of["most"]);

    // the columns are pressed: below zero, in the other colour
    let (d, layer) = sent(s, json!({"mode": "bars", "what": "axial", "kind": "column"}));
    let colors: BTreeSet<[u8; 3]> = layer.veils.iter().map(|v| v.rgb).collect();
    assert_eq!(colors.len(), 2, "one, and the same pale where a beam stands on them: {colors:?}");
    assert!(colors.contains(&[0x25, 0x7D, 0xE0]));
    assert_eq!(parts_of(&d).len(), 19);
    let q = |more: Value| { let mut q = json!({"op": "results", "session": s, "mode": "bars"}); q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); q };
    assert_eq!(no(q(json!({"what": "twist"}))), "results_no_force");
    assert_eq!(no(q(json!({"storey": "Attic"}))), "results_no_storey");
    assert_eq!(no(q(json!({"combination": "cmb-99"}))), "results_no_combination");
}

#[test]
fn a_slab_has_two_maps_at_worst_and_one_under_a_combination() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let moments = |what: &str| f.list("slabs").iter().map(|x| (x["on"].clone(), x["moments"].as_array().unwrap().iter().find(|m| m["what"] == what).unwrap().clone())).collect::<Vec<_>>();
    let greatest = |sign: f64| moments("moment_x").iter().flat_map(|m| m.1["peaks"].as_array().unwrap().clone()).map(|p| p["value"].as_f64().unwrap() * sign).fold(0.0, f64::max);
    let (bottom, below) = sent(s, json!({"mode": "slabs"}));
    let (top, over) = sent(s, json!({"mode": "slabs", "side": "top"}));
    near(&bottom["most"], greatest(1.0), 0.01);
    near(&top["most"], greatest(-1.0), 0.01);
    assert_ne!(bottom["scale"]["colors"], top["scale"]["colors"]);
    let cells: usize = f.list("slabs").iter().map(|x| x["cells"].as_array().unwrap().len()).sum();
    assert_eq!((below.solids.len(), over.solids.len()), (cells * 6, cells * 6), "every cell, whatever is in it");
    // a map is read by its scale: no light on it
    assert!(below.solids.iter().all(|v| v.along == -2.0));
    // what lies on a column is grey, whatever its number is
    let grey = |v: &Vertex| v.rgb == [0xB9, 0xBE, 0xC3];
    for v in &over.solids {
        let i = top["items"][v.id as usize - 1]["cell"].as_u64().unwrap();
        assert_eq!(grey(v), [0, 3, 12, 15].contains(&i), "cell {i}");
    }
    // over its slab, and not in it
    let slab = f.of("slabs", "slb-1");
    let z = below.solids.iter().filter(|v| bottom["items"][v.id as usize - 1]["guid"] == slab["on"]).map(|v| v.at[2]).fold(f64::MAX, f64::min);
    assert!(z > slab["points"][0][2].as_f64().unwrap() / 1000.0 + 0.05, "{z}");

    let (d, _) = sent(s, json!({"mode": "slabs", "what": "moment_y", "combination": "cmb-2"}));
    let k = f.factors("cmb-2");
    let over = |i: usize| [0, 3, 12, 15].contains(&i);
    let most = moments("moment_y").iter().flat_map(|m| f.under(&m.1, &k).into_iter().enumerate().filter(|x| !over(x.0)).map(|x| x.1).collect::<Vec<_>>()).map(f64::abs).fold(0.0, f64::max);
    near(&d["most"], most, 0.01);
    assert_eq!((&d["scale"]["from"], d["scale"]["colors"].as_array().unwrap().len()), (&json!(-d["most"].as_f64().unwrap()), 9));
}

/// The four fields may be missing: then every number counts, and the largest of the net are the largest.
#[test]
fn a_file_without_faces_is_shown_as_it_is() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let mut old = f.0.clone();
    old.as_object_mut().unwrap().remove("summary");
    for (list, forces, own) in [("bars", "forces", "free_mm"), ("slabs", "moments", "over")] {
        for x in old[list].as_array_mut().unwrap() {
            assert!(x.as_object_mut().unwrap().remove(own).is_some());
            for m in x[forces].as_array_mut().unwrap() {
                assert!(m.as_object_mut().unwrap().remove("peaks").is_some());
            }
        }
    }
    let (new, _) = sent(s, json!({"mode": "bars", "kind": "beam"}));
    assert_eq!(results(s, json!({"with": {"text": old.to_string()}}))["summary"], json!([]));
    let (d, layer) = sent(s, json!({"mode": "bars", "kind": "beam"}));
    let beam = f.of("bars", "bem-14");
    let least = numbers(&beam["forces"][0]["least"]).into_iter().fold(f64::MAX, f64::min);
    assert!(label(&d, beam["on"].as_str().unwrap()).iter().any(|l| l["moment"] == least), "{least}");
    assert!(d["most"].as_f64() > new["most"].as_f64() && d["aside"].is_null() && !new["aside"].is_null());
    assert_eq!(layer.veils.iter().map(|v| v.rgb).collect::<BTreeSet<_>>().len(), 2, "nothing is pale");
    let of = results(s, json!({"of": beam["on"], "at": 0}));
    assert_eq!((&of["forces"][0]["least"], &of["here"]["counts"], &of["forces"][0]["peaks"]), (&json!(least), &json!(true), &Value::Null));
    let (d, layer) = sent(s, json!({"mode": "slabs"}));
    assert!(d["aside"].is_null() && layer.solids.iter().all(|v| v.rgb != [0xB9, 0xBE, 0xC3]));
}

#[test]
fn a_touch_tells_all_that_is_known_of_a_part_and_of_a_place() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let beam = f.of("bars", "bem-14");
    let g = beam["on"].as_str().unwrap();
    let d = results(s, json!({"of": g, "mode": "bars", "at": 3, "combination": "cmb-1"}));
    assert_eq!((&d["class"], &d["name"], &d["checks"][0]["span_mm"], &d["checks"][0]["limit"]), (&json!("IfcBeam"), &json!("bem-14"), &json!(3600.0), &json!(18.0)));
    let m = &beam["forces"][0];
    let here = &d["here"]["forces"][0];
    assert_eq!((&d["here"]["mm"], &here["most"], &here["least"], &here["axis"]), (&json!(1800.0), &m["most"][3], &m["least"][3], &Value::Null), "{d}");
    near(&here["now"][0], f.under(m, &f.factors("cmb-1"))[3], 0.01);
    // the whole beam: the largest numbers between its supports, each with what it stands under; the axis of a column says nothing
    assert_eq!((&d["forces"][0]["least"], &d["forces"][0]["peaks"][1]["combination"], &d["here"]["counts"]), (&m["peaks"][1]["value"], &json!("cmb-2"), &json!(true)));
    let d = results(s, json!({"of": g, "at": 0}));
    assert_eq!((&d["here"]["forces"][0]["least"], &d["here"]["counts"]), (&m["least"][0], &json!(false)));
    // a column bends in two planes, each has its axis
    let column = f.list("bars").iter().find(|b| b["forces"].as_array().unwrap().len() == 3).unwrap();
    let d = results(s, json!({"of": column["on"]}));
    let axes: Vec<&Value> = d["forces"].as_array().unwrap().iter().map(|x| &x["axis"]).collect();
    assert_eq!(axes, [&json!("y"), &json!("x"), &Value::Null], "{d}");
    assert_eq!(d["checks"], json!([]));

    let slab = f.of("slabs", "slb-1");
    let d = results(s, json!({"of": slab["on"], "cell": 5, "mode": "shape"}));
    assert_eq!((&d["here"]["moments"][1]["most"], &d["here"]["moments"][1]["name"]), (&slab["moments"][1]["most"][5], &json!("Изгибающий момент вдоль Y")));
    assert!(d["here"]["moved_mm"][2].as_f64().unwrap() < -1.0, "{}", d["here"]);
    assert_eq!((&d["here"]["counts"], &d["moments"][0]["most"]), (&json!(true), &slab["moments"][0]["peaks"][0]["value"]));
    assert_eq!(results(s, json!({"of": slab["on"], "cell": 3}))["here"]["counts"], false);

    // a pile: what each load case gives it, all of them without factors, and how far it goes down
    let pile = f.of("piles", "pil-1");
    let d = results(s, json!({"of": pile["on"]}));
    let up: f64 = pile["kn"].as_array().unwrap().iter().map(|k| k[2].as_f64().unwrap()).sum();
    near(&d["kn"], up, 0.01);
    near(&d["down_mm"], numbers(&pile["down_mm"]).iter().sum(), 0.01);
    assert_eq!((d["by_case"].as_array().unwrap().len(), &d["axes"], &d["storey"]), (5, &json!("1/А"), &json!("base")));
    assert_eq!(no(json!({"op": "results", "session": s, "of": "1oe63b1sM7zf7SWu$SON3h"})), "results_no_element");
    for (g, k, n) in [(g, "at", 99), (slab["on"].as_str().unwrap(), "cell", 16)] {
        let mut q = json!({"op": "results", "session": s, "of": g});
        q[k] = json!(n);
        assert_eq!(no(q), "param_out_of_range");
    }
}

#[test]
fn a_picture_for_a_report_has_the_notes_on_it_and_the_app_is_asked_the_same() {
    let _g = setup();
    let s = house();
    let q = |r: Value| json!({"op": "view", "session": s, "size": [640, 420], "camera": {"preset": "iso_sw"}, "results": r});
    let mut seen = vec![bundle(q(Value::Null)).1];
    for r in [json!("used"), json!("shape"), json!("bars"), json!("slabs"), json!({"mode": "slabs", "combination": "cmb-1"}), json!({"mode": "used", "walls": true})] {
        let (d, png) = bundle(q(r.clone()));
        assert_eq!(&png[..4], b"\x89PNG");
        assert_eq!((&d["results"]["model"], d["results"]["notes"].as_array().unwrap().len()), (&json!("same"), 2), "{r}: {}", d["results"]);
        assert!(!seen.contains(&png), "{r}");
        seen.push(png);
    }
    let dir = DIR.get().unwrap().join("house-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture("sikkatu-house-b.ifc"), dir.join("model.ifc")).unwrap();
    let show = |r: Value| json!({"op": "show", "file": "house-1/model.ifc", "results": r});
    for (r, look) in [
        (json!({"mode": "bars", "what": "moment", "kind": "beam", "storey": "Этаж 2", "combination": "cmb-4"}), json!({"mode": "bars", "what": "moment", "kind": "beam", "storey": "Этаж 2", "combination": "cmb-4"})),
        (json!("used"), json!({"mode": "used"})),
    ] {
        ok(show(r));
        let asked = ok(json!({"op": "show_take", "pending": true}));
        assert_eq!(asked["requests"][0]["look"], json!({"results": look}), "{asked}");
    }
    for (bad, reason) in [(json!({"mode": "bear"}), "param_unknown_value"), (json!({"mode": "slabs", "what": "shear"}), "param_unknown_value"), (json!(5), "param_not_object"), (json!({"mode": "shape", "times": "big"}), "param_out_of_range")] {
        assert_eq!(no(show(bad.clone())), reason);
        assert_eq!(no(q(bad)), reason);
    }
}

/// A sag tells the combination that it is worst under, when the file says so; nobody guesses it.
#[test]
fn a_check_names_its_combination_when_the_file_does() {
    let _g = setup();
    let (s, mut v) = (house(), File::read().0);
    let g = File::read().guid("bem-14");
    assert_eq!(results(s, json!({"of": g}))["checks"][0]["combination"], Value::Null);
    v["elements"][&g]["checks"][0]["combination"] = json!(2);
    let d = results(s, json!({"with": {"text": v.to_string()}}));
    let c = d["checks"].as_array().unwrap().iter().find(|c| c["guid"] == g).unwrap();
    assert_eq!((&c["combination"], &d["checks"][0]["combination"]), (&json!("cmb-3"), &Value::Null), "a pile has none");
    assert_eq!(results(s, json!({"of": g}))["checks"][0]["combination"], "cmb-3");
    v["elements"][&g]["checks"][0]["combination"] = json!(99);
    assert_eq!(no(json!({"op": "results", "session": s, "with": {"text": v.to_string()}})), "results_damaged");
}

/// Why there are no results: SIKKATU says it in the manifest beside the model.
#[test]
fn the_manifest_tells_why_there_are_no_results() {
    let _g = setup();
    let d = DIR.get().unwrap().join("left-out");
    std::fs::create_dir_all(&d).unwrap();
    for n in ["model.ifc", "model.edited.ifc", "other.ifc"] {
        std::fs::copy(fixture("sikkatu-house-b.ifc"), d.join(n)).unwrap();
    }
    let ask = |name: &str, op: &str| {
        let s = open(&d.join(name));
        let (_, v) = ask(&json!({"op": op, "session": s}));
        assert_eq!(v["error"]["code"], "not_found", "{v}");
        v["error"].clone()
    };
    let put = |t: &str| std::fs::write(d.join("manifest.json"), t).unwrap();
    let files = r#""files":[{"path":"model.ifc"}],"run_id":null"#;
    put(&format!(r#"{{{files},"left_out":[{{"code":"stale-results","message":"Расчёт устарел: стены изменились.","path":"model.results.json"}}]}}"#));
    for n in ["model.ifc", "model.edited.ifc"] {
        let e = ask(n, "results");
        assert_eq!((&e["reason"], &e["msg"]), (&json!("results_left_out"), &json!("SIKKATU left the results out: Расчёт устарел: стены изменились.")), "{n}");
        assert_eq!(e["details"]["code"], "stale-results");
    }
    // the manifest says nothing of the loads, nor of another model
    assert_eq!((&ask("model.ifc", "loads")["reason"], &ask("other.ifc", "results")["reason"]), (&json!("loads_missing"), &json!("results_missing")));
    put(&format!(r#"{{{files},"left_out":[]}}"#));
    assert_eq!((&ask("model.ifc", "results")["reason"], &ask("other.ifc", "results")["reason"]), (&json!("results_not_run"), &json!("results_missing")));
    // a manifest that is damaged or of something else is no reason
    for t in ["{", "[]", r#"{"left_out":5}"#, r#"{"left_out":[{"path":"model.results.json"}]}"#, r#"{"left_out":[],"files":[{"path":"model.ifc"}],"run_id":"solve-1"}"#] {
        put(t);
        assert_eq!(ask("model.ifc", "results")["reason"], "results_missing", "{t}");
    }
    // with the file itself there is nothing to explain
    std::fs::copy(fixture("sikkatu-house-b.results.json"), d.join("model.results.json")).unwrap();
    assert_eq!(results(open(&d.join("model.ifc")), json!({}))["model"], "same");
}

#[test]
fn a_file_that_is_not_there_or_not_right_is_said_so() {
    let _g = setup();
    let d = DIR.get().unwrap().join("beside");
    std::fs::create_dir_all(&d).unwrap();
    let ifc = d.join("home.ifc");
    std::fs::copy(fixture("sikkatu-house-b.ifc"), &ifc).unwrap();
    let s = open(&ifc);
    let why = |s: u64| no(json!({"op": "results", "session": s}));
    assert_eq!(why(s), "results_missing");
    let put = |t: &str| std::fs::write(d.join("home.results.json"), t).unwrap();
    let text = text();
    // the loads beside the same model are another file
    let loads = std::fs::read_to_string(fixture("sikkatu-house-b.loads.json")).unwrap();
    let other = |from: &str, to: &str| {
        assert!(text.contains(from), "{from}");
        text.replacen(from, to, 1)
    };
    for (t, reason) in [
        ("{".to_string(), "results_damaged"),
        (loads, "not_results"),
        (other("\"version\": 1", "\"version\": 3"), "results_newer"),
        // a number too many, a corner that is not there, a limit of nothing
        (other("\"at_mm\":[", "\"at_mm\":[0,"), "results_damaged"),
        (other("\"cells\":[[", "\"cells\":[[99,"), "results_damaged"),
        (other("\"limit\":", "\"limit\":0,\"was\":"), "results_damaged"),
        // a combination, a cell and a stretch that are not there
        (other("\"combination\":0", "\"combination\":99"), "results_damaged"),
        (other("\"over\":[0,", "\"over\":[99,"), "results_damaged"),
        (other("\"free_mm\":[[", "\"free_mm\":[[0,"), "results_damaged"),
    ] {
        put(&t);
        assert_eq!(why(s), reason, "{}", &t[..t.len().min(60)]);
    }
    // a check and a force that are not known yet are read and named as the file does
    put(&other("\"checks\":[]", "\"checks\":[{\"what\":\"strength\",\"value\":3,\"limit\":2,\"unit\":\"kN·m\"}]").replacen("\"axial\":\"", "\"strength\":\"Прочность\",\"axial\":\"", 1).replacen("\"what\":\"shear\"", "\"what\":\"warp\"", 1));
    let r = results(s, json!({}));
    assert_eq!((&r["checks"][0]["check"], &r["checks"][0]["share"], &r["model"]), (&json!("Прочность"), &json!(1.5), &json!("same")));
    assert_eq!(results(s, json!({"mode": "used"}))["checked"], 89);

    // the house was edited since: what is gone is said
    put(&text);
    let g = File::read().guid("bem-14");
    ok(json!({"op": "edit", "session": s, "action": "delete", "target": g}));
    let r = results(s, json!({}));
    assert_eq!((&r["model"], &r["missing"]), (&json!("changed"), &json!([g])));
    for mode in ["used", "shape", "bars", "slabs"] {
        results(s, json!({ "mode": mode }));
    }
    // given by hand, for a model that has none beside it
    std::fs::copy(fixture("sikkatu-house-b.ifc"), d.join("alone.ifc")).unwrap();
    let s = open(&d.join("alone.ifc"));
    assert_eq!(why(s), "results_missing");
    let r = results(s, json!({"with": {"text": text, "name": "from mail.json"}}));
    assert_eq!((&r["file"], &r["model"]), (&json!("from mail.json"), &json!("same")));
    let s = ok(json!({"op": "new_dxf", "name": "sheet"}))["session"].as_u64().unwrap();
    let (_, v) = ask(&json!({"op": "results", "session": s}));
    assert_eq!(v["error"]["code"], "not_supported_for_format", "{v}");
}

#[test]
fn a_case_that_stands_in_for_another_moves_the_house_only_when_it_is_asked_for() {
    let _g = setup();
    let d = DIR.get().unwrap().join("snow-results");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(fixture("sikkatu-house-b.ifc"), d.join("home.ifc")).unwrap();
    // every list that goes by load cases gets the last of them once more
    fn once_more(v: &mut Value, n: usize) {
        match v {
            Value::Object(o) => {
                for (k, x) in o {
                    match (k.as_str(), x.as_array_mut()) {
                        ("factors", Some(a)) => a.push(json!(0.0)),
                        ("cases" | "shift_mm" | "kn" | "down_mm", Some(a)) if a.len() == n => a.push(a[n - 1].clone()),
                        _ => once_more(x, n),
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| once_more(x, n)),
            _ => {}
        }
    }
    let mut v: Value = serde_json::from_str(&text()).unwrap();
    once_more(&mut v, 5);
    (v["version"], v["cases"][5]["id"], v["cases"][5]["instead_of"]) = (json!(2), json!("lc-6"), json!("lc-5"));
    std::fs::write(d.join("home.results.json"), v.to_string()).unwrap();
    let (s, was) = (open(&d.join("home.ifc")), house());
    let of = |s: u64, more: Value| results(s, more);
    let pile = v["piles"][0]["on"].clone();
    let (a, b) = (of(s, json!({"of": pile, "mode": "shape"})), of(was, json!({"of": pile, "mode": "shape"})));
    assert_eq!((&a["kn"], &a["down_mm"]), (&b["kn"], &b["down_mm"]));
    let table = |s: u64| of(s, json!({"all": true}))["table"]["piles"][0].clone();
    assert_eq!((&table(s)["all_kn"], &table(s)["down_mm"]), (&table(was)["all_kn"], &table(was)["down_mm"]));
    assert_eq!(table(s)["kn"].as_array().unwrap().len(), 6);
    assert_eq!(no(json!({"op": "results", "session": s, "mode": "shape", "cases": ["lc-5", "lc-6"]})), "results_cases_apart");
    let one = |id: &str| of(s, json!({"of": pile, "mode": "shape", "cases": [id]}))["kn"].clone();
    assert_eq!(one("lc-6"), one("lc-5"));
}

/// What a mistake of those who build leaves of each part: the file as SIKKATU writes it with the bars that it has chosen.
#[test]
fn what_a_mistake_leaves_is_shown_on_the_house() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    assert_eq!(no(json!({"op": "results", "session": s, "mode": "mistakes"})), "results_no_mistakes");
    assert_eq!(results(s, json!({}))["design"], Value::Null);
    let (beam, slab, column) = (f.guid("bem-14"), f.guid("ftg-1"), f.list("bars").iter().map(|b| b["on"].as_str().unwrap().to_string()).find(|g| f.0["elements"][g]["id"].as_str().unwrap().starts_with("col")).unwrap());
    let mut v = f.0.clone();
    v["design"] = json!({
        "run": "design-1", "kg": 5609, "steel": [{"class": "A400", "grade": "SD40"}], "stock_mm": [10000, 12000], "watch": [{"guid": beam, "mistake": "ties", "carries": 0.95}],
        "parts": {
            beam.clone(): {"mark": "B14", "left": {"ties": 0.95, "bottom": 1.3}}, slab.clone(): {"mark": "F1", "left": {"bottom": 1.2, "top": 4.0}}, column.clone(): {"mark": "C2", "left": {"bar": 1.07}},
            "0000000000000000000000": {"mark": "P1"},
        },
    });
    let given = |more: Value| { let mut q = more; q["with"] = json!({"text": v.to_string(), "name": "b.results.json"}); results(s, q) };
    let d = given(json!({"lang": "ru"}))["design"].clone();
    assert_eq!((&d["stock"], &d["steel"], &d["kg"]), (&json!([10.0, 12.0]), &json!([{"class": "A400", "grade": "SD40"}]), &json!(5609.0)));
    let rows: Vec<(&str, &str, f64, bool)> = d["mistakes"].as_array().unwrap().iter().map(|m| (m["mark"].as_str().unwrap(), m["mistake"].as_str().unwrap(), m["carries"].as_f64().unwrap(), m["watch"].as_bool().unwrap())).collect();
    assert_eq!(rows, [("B14", "ties", 0.95, true), ("C2", "bar", 1.07, false), ("F1", "bottom", 1.2, false)]);
    assert_eq!(d["mistakes"][0]["text"], "Если поставить хомуты вдвое реже, элемент держит только 0,95 нагрузок и упадёт.");
    // of a raft every second bar of a way is meant, of a beam one bar
    assert_eq!(d["mistakes"][2]["text"], "Если забыть каждый второй нижний стержень, элемент ещё держит 1,20 нагрузок.");
    assert_eq!(d["kinds"].as_array().unwrap().iter().map(|k| k["what"].as_str().unwrap()).collect::<Vec<_>>(), ["bar", "bottom", "top", "ties"]);
    let one = given(json!({"of": beam, "lang": "ru"}));
    assert_eq!((one["mark"].as_str(), one["mistakes"][1]["text"].as_str()), (Some("B14"), Some("Если забыть нижний стержень или взять тоньше, элемент ещё держит 1,30 нагрузок.")));

    // on the house each part has the number of its worst mistake, or of the one that is asked for
    let (d, layer) = sent(s, json!({"mode": "mistakes"}));
    assert_eq!((d["labels"].as_array().unwrap().len(), &d["told"], &d["combination"]), (3, &json!(3), &Value::Null));
    assert_eq!(label(&d, &beam)[0]["text"], "0,95");
    assert!(layer.solids.is_empty());
    let (d, _) = sent(s, json!({"mode": "mistakes", "what": "bottom"}));
    assert_eq!((label(&d, &beam)[0]["text"].as_str(), label(&d, &column).len()), (Some("1,3"), 0));
    assert_eq!(no(json!({"op": "results", "session": s, "mode": "mistakes", "what": "pile"})), "results_no_mistakes");
    // the colours: under one it falls, and what is forgiven twice over is of the calmest
    let look = ok(json!({"op": "view", "session": s, "results": {"mode": "mistakes"}, "size": [300, 300]}));
    let rows: Vec<(Option<f64>, Option<f64>, u64)> = look["legend"].as_array().unwrap().iter().filter(|r| r["none"] != true).map(|r| (r["from"].as_f64(), r["to"].as_f64(), r["count"].as_u64().unwrap())).collect();
    assert_eq!(rows.iter().map(|r| r.2).sum::<u64>(), 3, "{look:#}");
    assert!(rows.iter().any(|r| r.0 == Some(1.0) && r.1.is_none() && r.2 == 1), "{rows:?}");
}
