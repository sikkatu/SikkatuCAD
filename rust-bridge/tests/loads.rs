// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The loads of a house, as SIKKATU writes them beside its model: `loads`, and `loads` of `view` and `show`.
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
        let d = std::env::temp_dir().join(format!("sikkatu-loads-test-{}", std::process::id()));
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
    std::fs::read_to_string(fixture("sikkatu-house-b.loads.json")).unwrap()
}

fn open(path: &Path) -> u64 {
    ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap()
}

fn house() -> u64 {
    open(&fixture("sikkatu-house-b.ifc"))
}

fn loads(s: u64, more: Value) -> Value {
    let mut q = json!({"op": "loads", "session": s});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ok(q)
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

    fn kn(&self, guid: &str, factors: &[f64]) -> f64 {
        self.0["elements"][guid]["kn"].as_array().unwrap().iter().zip(factors).map(|(k, f)| k.as_f64().unwrap() * f).sum()
    }

    /// The GlobalId of the column at these axes.
    fn column(&self, axes: &str) -> String {
        self.0["elements"].as_object().unwrap().iter().find(|e| e.1["axes"] == axes && e.1["id"].as_str().unwrap().starts_with("col-")).unwrap().0.clone()
    }
}

fn near(v: &Value, wanted: f64, by: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() <= by, "{v} is not {wanted}");
}

const ALL: [f64; 5] = [1.0; 5];

#[test]
fn the_file_beside_the_model_is_read_and_held_against_it() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let d = loads(s, json!({}));
    assert_eq!((&d["model"], &d["file"], &d["adds_up"]), (&json!("same"), &json!("sikkatu-house-b.loads.json"), &json!(true)), "{d}");
    assert_eq!((&d["missing"], &d["skipped"]), (&json!([]), &json!(0)));
    assert_eq!((&d["loads"], &d["elements"]), (&json!(f.list("loads").len()), &json!(f.0["elements"].as_object().unwrap().len())));
    let total: f64 = f.list("cases").iter().map(|c| c["total_kn"].as_f64().unwrap()).sum();
    near(&d["total_kn"], total, 0.01);
    near(&d["at_piles_kn"], total, 0.005 * total);
    let kinds: Vec<(&str, u64)> = d["kinds"].as_array().unwrap().iter().map(|k| (k["kind"].as_str().unwrap(), k["count"].as_u64().unwrap())).collect();
    assert_eq!(kinds, [("column", 19), ("beam", 58), ("slab", 11), ("footing", 1), ("pile", 19)]);
    // what one can look at apart: the raft, the stair of the first storey, the floor over it, the roof
    let parts: Vec<&str> = d["parts"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap_or_else(|| p["key"].as_str().unwrap())).collect();
    assert_eq!(parts, ["base", "Этаж 1", "Этаж 2", "roof"]);
    // columns as one reads axes on a plan
    let axes: Vec<&str> = d["columns"].as_array().unwrap().iter().map(|c| c["axes"].as_str().unwrap()).collect();
    assert_eq!(axes[..3], ["1/А", "1/Б", "1/В"]);
    assert_eq!((axes.len(), axes.iter().max_by_key(|a| a.len()).unwrap().chars().count()), (19, 3));
    let piles: Vec<&str> = d["piles"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!((piles[0], piles[1], piles[18]), ("pil-1", "pil-2", "pil-19"));
    // the piles of one cap are told apart by their numbers, and say where they are
    assert_eq!((&d["piles"][0]["axes"], &d["combinations"][0]["name"]), (&json!("1/А"), &f.list("combinations")[0]["name"]));
    let colors: std::collections::BTreeSet<&str> = d["cases"].as_array().unwrap().iter().map(|c| c["color"].as_str().unwrap()).collect();
    assert_eq!(colors.len(), 5);
}

#[test]
fn a_part_is_coloured_by_what_goes_through_it() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let (one, two) = (f.column("2/Г"), f.column("1/А"));
    let label = |d: &Value, axes: &str| d["labels"].as_array().unwrap().iter().find(|l| l["axes"] == axes).unwrap().clone();
    let d = loads(s, json!({"mode": "bear"}));
    near(&label(&d, "2/Г")["kn"], f.kn(&one, &ALL), 0.01);
    assert_eq!(label(&d, "2/Г")["text"], format!("2/Г  {} т", format!("{:.1}", f.kn(&one, &ALL) / 9.81).trim_end_matches(".0").replace('.', ",")));

    // a combination is a factor for each case, and a case that is off is none of it
    let c = f.list("combinations").iter().find(|c| c["id"] == "cmb-1").unwrap()["factors"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
    let d = loads(s, json!({"mode": "bear", "combination": "cmb-1", "unit": "kN"}));
    near(&label(&d, "1/А")["kn"], f.kn(&two, &c), 0.01);
    assert!(label(&d, "1/А")["text"].as_str().unwrap().ends_with(" кН"), "{}", label(&d, "1/А"));
    let d = loads(s, json!({"mode": "bear", "combination": "cmb-1", "cases": ["lc-1", "lc-4"]}));
    assert_eq!(d["factors"], json!([c[0], 0.0, 0.0, c[3], 0.0]));
    near(&label(&d, "1/А")["kn"], f.kn(&two, &[c[0], 0.0, 0.0, c[3], 0.0]), 0.01);

    // a pile by the part of what it may carry, whatever the combination: the factors are in what it may carry
    for more in [json!({"mode": "bear", "kind": "pile"}), json!({"mode": "bear", "kind": "pile", "combination": "cmb-1"})] {
        let d = loads(s, more);
        let mut shares: Vec<f64> = d["labels"].as_array().unwrap().iter().map(|l| l["share"].as_f64().unwrap()).collect();
        shares.sort_by(f64::total_cmp);
        assert_eq!((shares.len(), shares[18]), (19, 1.04), "{shares:?}");
        assert!(shares[17] < 0.9);
    }
}

/// The JSON and the bytes of a binary call.
fn bundle(q: Value) -> (Value, Vec<u8>) {
    let b = call_bytes(&q.to_string(), true);
    let parts = unpack(&b).unwrap();
    assert!(parts.len() > 1, "{q}: {}", ask(&q).1);
    (serde_json::from_slice(parts[0]).unwrap(), parts[1].to_vec())
}

/// A layer as the app reads it: the ids of its solid and of its translucent vertices, and how high the latter are.
struct Sent {
    solids: Vec<u32>,
    veils: Vec<u32>,
    heights: Vec<f64>,
}

fn sent(s: u64, more: Value) -> (Value, Sent) {
    let mut q = json!({"op": "loads", "session": s, "bundle": true});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let (meta, b) = bundle(q);
    assert_eq!(&b[..4], b"SKLY");
    let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (n, m, l, stride) = (word(8) as usize, word(12) as usize, word(16) as usize, word(20) as usize);
    assert_eq!((word(4), b.len()), (1, 48 + (n + m + l) * stride));
    let z0 = f64::from_le_bytes(b[40..48].try_into().unwrap());
    let ids = |from: usize, n: usize| (from..from + n).map(|i| word(48 + i * stride + 12)).collect::<Vec<_>>();
    let heights = (n..n + m).map(|i| z0 + f64::from(f32::from_le_bytes(b[48 + i * stride + 8..48 + i * stride + 12].try_into().unwrap()))).collect();
    (meta, Sent { solids: ids(0, n), veils: ids(n, m), heights })
}

#[test]
fn what_lies_on_a_storey_lies_there_once() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let all = f.list("loads");
    // the loads that the picture has, by their place in the file and behind it in `surfaces`
    let shown = |d: &Value| -> Vec<usize> { d["items"].as_array().unwrap().iter().map(|i| i["load"].as_u64().unwrap() as usize).collect() };
    let (d, _) = sent(s, json!({"mode": "loads"}));
    let seen = shown(&d);
    // the roof and the stair are drawn where they are, not a second time on the beams that carry them
    let roof = f.list("surfaces")[0]["on"].as_str().unwrap();
    assert!(all.iter().any(|l| l["from"] == roof));
    assert!(seen.iter().all(|i| all.get(*i).is_none_or(|l| l["from"] != roof)));
    assert_eq!(seen.iter().filter(|i| **i >= all.len()).count(), f.list("surfaces").len());
    let total: f64 = f.list("cases").iter().map(|c| c["total_kn"].as_f64().unwrap()).sum();
    near(&json!(d["sums"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>()), total, 0.1);

    // the floor over the first storey: its slabs with the rooms on them, and the fences on its beams
    let (d, layer) = sent(s, json!({"mode": "loads", "storey": "этаж 2"}));
    let seen = shown(&d);
    assert!(seen.iter().all(|i| all.get(*i).is_none_or(|l| (2900.0..3500.0).contains(&l["points"][0][2].as_f64().unwrap()))), "{seen:?}");
    let sum: f64 = seen.iter().map(|i| all.get(*i).unwrap_or_else(|| &f.list("surfaces")[i - all.len()])["kn"].as_f64().unwrap()).sum();
    near(&json!(d["sums"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>()), sum, 0.1);
    assert_eq!(layer.solids.iter().filter(|i| **i != 0).count(), 0, "arrows are not touched");
    assert_eq!(layer.veils.iter().collect::<std::collections::BTreeSet<_>>().len(), seen.len());
    // the room says all that lies on its floor, the slab with it: 0.13 m of concrete, the covering, the people
    let slab = all.iter().find(|l| l["what"] == "frame" && l["kind"] == "area" && l["points"][0][2] == 3100).unwrap()["kpa"].as_f64().unwrap();
    let room = d["labels"].as_array().unwrap().iter().find(|l| l["name"] == "Спальня 1").unwrap();
    near(&room["kpa"], slab + 1.18 + 1.5, 0.01);
    // as high as it is heavy, one on the other: the wall stands on the weight of its beam, and is lower at its other end
    let of = |what: &str, on: &Value, end: usize| all.iter().find(|l| l["what"] == what && l["kind"] == "line" && l["on"] == *on).unwrap()["kn_m"][end].as_f64().unwrap();
    let sloping = all.iter().find(|l| l["what"] == "wall" && l["kn_m"][0] != l["kn_m"][1]).unwrap();
    for end in [0, 1] {
        let z = 3.1 + (of("frame", &sloping["on"], end) + of("wall", &sloping["on"], end)) * 0.055;
        assert!(layer.heights.iter().any(|h| (h - z).abs() < 0.001), "{z}");
    }

    // the raft alone, and a case that is off
    let (d, _) = sent(s, json!({"mode": "loads", "storey": "base"}));
    assert_eq!(shown(&d).len(), 1, "{}", d["items"]);
    let (d, _) = sent(s, json!({"mode": "loads", "cases": ["lc-4"]}));
    assert!(shown(&d).iter().all(|i| all.get(*i).unwrap_or_else(|| &f.list("surfaces")[i - all.len()])["case"] == "lc-4"));
    assert_eq!(no(json!({"op": "loads", "session": s, "mode": "loads", "storey": "Attic"})), "loads_no_storey");
}

/// The files of before `storey`, `name` and the axes of all parts are read as they were.
#[test]
fn a_file_of_before_finds_its_storeys_by_height() {
    let _g = setup();
    let s = house();
    let mut old = File::read().0;
    for l in ["loads", "surfaces"].iter().flat_map(|k| old[*k].as_array().unwrap().clone()).collect::<Vec<_>>() {
        assert!(l["storey"].is_string(), "{l}");
    }
    for k in ["loads", "surfaces", "combinations"] {
        for l in old[k].as_array_mut().unwrap() {
            l.as_object_mut().unwrap().remove(if k == "combinations" { "name" } else { "storey" });
        }
    }
    let sums = |with: Value| -> Vec<Value> {
        let mut q = json!({"mode": "loads"});
        ["base", "Этаж 1", "Этаж 2", "roof"]
            .map(|p| {
                q["storey"] = json!(p);
                q["with"] = with.clone();
                loads(s, q.clone())["sums"].clone()
            })
            .to_vec()
    };
    let new = sums(json!({"text": text()}));
    assert_eq!(sums(json!({"text": old.to_string()})), new);
    assert_eq!(loads(s, json!({}))["combinations"][0]["name"], Value::Null);
    // the file has the last word: a load that it puts on another storey is there
    let l = old["loads"].as_array_mut().unwrap().iter_mut().find(|l| l["what"] == "wall").unwrap();
    l["storey"] = json!("roof");
    assert_ne!(sums(json!({"text": old.to_string()})), new);
}

#[test]
fn a_touch_tells_what_a_number_is_made_of() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let i = f.list("loads").iter().position(|l| l["what"] == "people" && l["kind"] == "area" && !l["from"].is_null()).unwrap();
    let own = &f.list("loads")[i];
    let d = loads(s, json!({"load": i, "mode": "loads", "combination": "cmb-1"}));
    assert_eq!((&d["name"], &d["case"]["id"], &d["factor"]), (&json!("Люди и мебель"), &json!("lc-4"), &json!(1.3)));
    near(&d["kpa"], own["kpa"].as_f64().unwrap() * 1.3, 0.01);
    near(&d["kn"], own["kn"].as_f64().unwrap() * 1.3, 0.01);
    assert_eq!((&d["from"]["class"], &d["on"]["class"]), (&json!("IfcSpace"), &json!("IfcSlab")), "{d}");
    assert_eq!((&d["values"][0]["value"], &d["values"][0]["source"]), (&json!(1.5), &json!("СП 20.13330.2016, таблица 8.3")));

    // and all that lies in the same room, the slab first
    let here: Vec<(&str, f64)> = d["here"].as_array().unwrap().iter().map(|h| (h["what"].as_str().unwrap(), h["much"].as_f64().unwrap())).collect();
    assert_eq!(here.iter().map(|h| h.0).collect::<Vec<_>>(), ["frame", "floor", "people"]);
    near(&json!(here[1].1), 1.18 * 1.3, 0.01);
    near(&d["here_all"], here.iter().map(|h| h.1).sum(), 0.02);
    // a wall on a beam: its number in the middle of it, with the weight of the beam under it
    let i = f.list("loads").iter().position(|l| l["what"] == "wall" && l["kn_m"][0] != l["kn_m"][1]).unwrap();
    let d = loads(s, json!({"load": i}));
    assert_eq!((&d["here"][0]["what"], &d["here"][1]["what"]), (&json!("frame"), &json!("wall")), "{d}");
    near(&d["here"][1]["much"], 5.0, 0.01);

    // a column: its own weight and what comes to it is all that goes through it, and it hands on the same
    let g = f.column("2/Г");
    let d = loads(s, json!({"of": g}));
    let sum = |k: &str| d[k].as_array().unwrap().iter().map(|x| x["kn"].as_f64().unwrap()).sum::<f64>();
    near(&d["kn"], f.kn(&g, &ALL), 0.01);
    near(&json!(sum("lies") + sum("comes")), f.kn(&g, &ALL), 0.1);
    near(&json!(sum("goes")), f.kn(&g, &ALL), 0.05);
    assert_eq!((&d["axes"], &d["comes"][0]["class"], &d["goes"][0]["role"]), (&json!("2/Г"), &json!("IfcBeam"), &json!("raft")));
    let wall = "1oe63b1sM7zf7SWu$SON3h";
    assert_eq!(no(json!({"op": "loads", "session": s, "of": wall})), "loads_no_element");
    assert_eq!(no(json!({"op": "loads", "session": s, "load": 99999})), "loads_no_load");
}

/// The piles of a calculated house: their numbers are those of its calculation, and what a pile may carry is held against the
/// largest load that it can get, which no sum of the cases gives.
#[test]
fn a_pile_of_a_calculated_house_is_held_against_its_worst() {
    let _g = setup();
    let s = house();
    let mut v = File::read().0;
    let (g, _) = v["elements"].as_object().unwrap().iter().find(|e| e.1["id"] == "pil-1").map(|(g, e)| (g.clone(), e.clone())).unwrap();
    assert_eq!(loads(s, json!({}))["run"], Value::Null, "by levers");
    v["run"] = json!("solve-1");
    v["elements"][&g]["most_kn"] = json!(194.7);
    let with = json!({"text": v.to_string()});
    let d = loads(s, json!({"with": with}));
    assert_eq!((&d["run"], &d["piles"][0]["most_kn"], &d["piles"][1]["most_kn"], &d["adds_up"]), (&json!("solve-1"), &json!(194.7), &Value::Null, &json!(true)));
    let share = |more: Value| {
        let mut q = json!({"mode": "bear", "kind": "pile"});
        q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let d = loads(s, q.clone());
        let label = d["labels"].as_array().unwrap().iter().find(|l| l["guid"] == g).unwrap()["share"].clone();
        q["of"] = json!(g);
        let card = loads(s, q);
        assert_eq!(card["share"], label);
        assert_eq!(card["most_kn"], 194.7);
        label
    };
    assert_eq!(share(json!({})), 1.1);
    // the limit is held against all the loads without factors, whatever combination is looked at
    assert_eq!(share(json!({"combination": "cmb-2"})), 1.1);
    let all: Vec<&str> = v["cases"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(share(json!({ "cases": all })), 1.1);
    // of some of the loads alone nobody knows the worst: what they add up to
    near(&share(json!({"cases": ["lc-1", "lc-2"]})), File::read().kn(&g, &[1.0, 1.0, 0.0, 0.0, 0.0]) / 177.0, 0.001);
}

/// What the customer calls heavy comes as a load of a kind of its own, with a word for it in the file.
#[test]
fn a_kind_of_load_that_is_new_has_the_word_of_the_file() {
    let _g = setup();
    let s = house();
    let mut v = File::read().0;
    let list = v["loads"].as_array_mut().unwrap();
    let mut tank = list.iter().find(|l| l["kind"] == "point").unwrap().clone();
    tank["what"] = json!("tank");
    tank["kn"] = json!(12.5);
    let on = tank["on"].as_str().unwrap().to_string();
    list.push(tank);
    v["names"]["tank"] = json!("Бак с водой");
    let d = loads(s, json!({"with": {"text": v.to_string()}}));
    assert_eq!(d["skipped"], 0);
    let d = loads(s, json!({ "of": on }));
    let lies = d["lies"].as_array().unwrap().iter().find(|l| l["what"] == "tank").unwrap_or_else(|| panic!("{d}"));
    assert_eq!((&lies["name"], &lies["kn"]), (&json!("Бак с водой"), &json!(12.5)));
    let d = loads(s, json!({"mode": "loads"}));
    let last = d["items"].as_array().unwrap().iter().filter_map(|i| i["load"].as_u64()).find(|i| loads(s, json!({ "load": i }))["what"] == "tank");
    assert_eq!(loads(s, json!({"load": last.unwrap()}))["name"], "Бак с водой", "it is on the picture and can be touched");
}

/// What lies on the frame and is no part of it can be touched too: a stair says how much it is, of what, and who takes it.
#[test]
fn what_is_no_part_of_the_frame_tells_what_it_puts_on_it() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let stair = f.list("loads").iter().find(|l| l["what"] == "stair").unwrap()["from"].as_str().unwrap();
    let mine: Vec<&Value> = f.list("loads").iter().filter(|l| l["from"] == stair).collect();
    let all: f64 = mine.iter().map(|l| l["kn"].as_f64().unwrap()).sum();
    let d = loads(s, json!({ "of": stair }));
    assert_eq!((&d["class"], &d["gives"]), (&json!("IfcStair"), &json!(true)), "{d}");
    assert!(mine.len() == 2 && all > 1.0, "the stair itself and the people on it");
    near(&d["kn"], all, 0.01);
    near(&json!(d["goes"].as_array().unwrap().iter().map(|g| g["kn"].as_f64().unwrap()).sum::<f64>()), all, 0.02);
    assert_eq!((&d["lies"][0]["what"], &d["lies"][1]["what"], &d["goes"][0]["guid"]), (&json!("stair"), &json!("people"), &mine[0]["on"]), "{d}");
    let made: Vec<&str> = d["values"].as_array().unwrap().iter().map(|v| v["text"].as_str().unwrap()).collect();
    assert!(!made.is_empty() && made.iter().enumerate().all(|(i, t)| !made[..i].contains(t)), "each once: {made:?}");
    // a load case that is off gives nothing
    let d = loads(s, json!({"of": stair, "cases": [mine.iter().find(|l| l["what"] == "people").unwrap()["case"]]}));
    assert_eq!(d["lies"].as_array().unwrap().len(), 1, "{d}");
    let d = loads(s, json!({"of": stair, "cases": []}));
    assert_eq!((&d["kn"], &d["lies"], &d["goes"], &d["values"]), (&json!(0.0), &json!([]), &json!([]), &json!([])), "{d}");
}

/// A water tank is `thg-1` in the model: a person is told of it by the word of the file.
#[test]
fn a_heavy_thing_goes_by_the_word_of_the_file() {
    let _g = setup();
    let s = house();
    let mut v = File::read().0;
    let thing = json!("0yBMqfsgk75wXs8ni3aRlC");
    let mut tank = v["loads"].as_array().unwrap().iter().find(|l| l["kind"] == "area").unwrap().clone();
    let (case, on) = (tank["case"].clone(), tank["on"].clone());
    for (k, x) in [("what", json!("thing")), ("kn", json!(10.1)), ("from", thing.clone())] {
        tank[k] = x;
    }
    let values = v["cases"].as_array().unwrap().iter().find(|c| c["id"] == case).unwrap()["values"].as_array().unwrap().len();
    tank["values"] = json!([values]);
    let list = v["loads"].as_array_mut().unwrap();
    // a thing on four slabs comes in pieces
    list.push(tank.clone());
    tank["kn"] = json!(0.4);
    list.push(tank);
    let last = list.len() - 1;
    v["cases"].as_array_mut().unwrap().iter_mut().find(|c| c["id"] == case).unwrap()["values"].as_array_mut().unwrap().push(json!({
        "of": ["thg-1"], "per": "plan", "source": "words of the client", "text": "water tank: 1030 kg, 1.10 x 1.10 m", "value": 8.35, "what": "thing"
    }));
    v["names"]["thing"] = json!("Your heavy things");
    loads(s, json!({"with": {"text": v.to_string()}}));
    let d = loads(s, json!({ "of": thing }));
    assert_eq!((&d["says"], &d["kn"]), (&json!("water tank"), &json!(10.5)), "{d}");
    assert_eq!((&d["goes"][0]["guid"], d["goes"].as_array().unwrap().len()), (&on, 1), "{d}");
    assert_eq!(d["values"][0]["text"], "water tank: 1030 kg, 1.10 x 1.10 m");
    assert_eq!(loads(s, json!({ "load": last }))["from"]["says"], "water tank");
}

#[test]
fn the_way_down_goes_through_every_part_that_hands_something_on() {
    let _g = setup();
    let (s, f) = (house(), File::read());
    let (d, layer) = sent(s, json!({"mode": "way"}));
    let through: std::collections::BTreeSet<&str> = d["items"].as_array().unwrap().iter().map(|i| i["guid"].as_str().unwrap()).collect();
    for p in f.list("passes") {
        assert!(through.contains(p["from"].as_str().unwrap()), "{p}");
    }
    let piles = d["labels"].as_array().unwrap().iter().filter(|l| l["id"].as_str().unwrap().starts_with("pil-")).count();
    assert_eq!((piles, d["labels"].as_array().unwrap().len()), (19, 38));
    assert!(layer.veils.is_empty() && layer.solids.iter().all(|i| *i > 0 && *i as usize <= through.len()));
    // the model is only a shadow under it: nothing of it is shown in full
    assert!(d["paint"]["shown"].as_array().unwrap().iter().all(|x| *x != 2), "{}", d["paint"]["shown"]);
    // nothing goes down of a case that is off
    let (d, _) = sent(s, json!({"mode": "way", "cases": []}));
    assert_eq!((&d["items"], &d["vertices"].as_u64().map(|n| n > 0)), (&json!([]), &Some(true)));
}

#[test]
fn a_picture_for_a_report_and_the_screen_of_the_app_take_the_same_words() {
    let _g = setup();
    let s = house();
    let q = |l: Value| json!({"op": "view", "session": s, "size": [640, 420], "camera": {"preset": "iso_sw"}, "loads": l});
    let (_, plain) = bundle(q(Value::Null));
    let mut seen = vec![plain];
    for l in [json!("way"), json!({"mode": "loads", "storey": "roof"}), json!({"mode": "bear", "kind": "pile"}), json!({"mode": "bear", "kind": "pile", "walls": false})] {
        let (d, png) = bundle(q(l.clone()));
        assert_eq!(&png[..4], b"\x89PNG");
        assert_eq!((&d["loads"]["model"], d["loads"]["sums"].as_array().unwrap().len()), (&json!("same"), 5), "{l}: {}", d["loads"]);
        assert!(!seen.contains(&png), "{l}");
        seen.push(png);
    }
    // what the request hides stays hidden
    let near = |f: Value| bundle(json!({"op": "view", "session": s, "size": [320, 200], "loads": "way", "filter": f})).1;
    assert_ne!(near(json!({})), near(json!({"hide_guids": ["1TrGBCa4s5EeJGql_Kcenj"]})));

    // the app is asked for the same: the screen of the loads opens with it
    let dir = DIR.get().unwrap().join("house-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture("sikkatu-house-b.ifc"), dir.join("model.ifc")).unwrap();
    let show = |l: Value| json!({"op": "show", "file": "house-1/model.ifc", "loads": l});
    for l in [json!({"mode": "loads", "storey": "Этаж 2", "combination": "cmb-1"}), json!({"mode": "way"})] {
        ok(show(l.clone()));
        let asked = ok(json!({"op": "show_take", "pending": true}));
        assert_eq!(asked["requests"][0]["look"], json!({"loads": l}), "{asked}");
    }
    for (bad, reason) in [(json!({"mode": "stress"}), "param_unknown_value"), (json!({"mode": "bear", "kind": "wall"}), "param_unknown_value"), (json!(5), "param_not_object")] {
        assert_eq!(no(show(bad.clone())), reason);
        assert_eq!(no(q(bad)), reason);
    }
    for (bad, reason) in [(json!({"combination": "cmb-99"}), "loads_no_combination"), (json!({"cases": ["lc-9"]}), "loads_no_case")] {
        assert_eq!(no(q(bad)), reason);
    }
}

#[test]
fn a_file_that_is_not_there_or_not_right_is_said_so() {
    let _g = setup();
    let d = DIR.get().unwrap().join("beside");
    std::fs::create_dir_all(&d).unwrap();
    let ifc = d.join("home.ifc");
    std::fs::copy(fixture("sikkatu-house-b.ifc"), &ifc).unwrap();
    let s = open(&ifc);
    let why = |s: u64| no(json!({"op": "loads", "session": s}));
    assert_eq!(why(s), "loads_missing");
    // it comes while the model is open: no second opening is needed
    let put = |t: &str| std::fs::write(d.join("home.loads.json"), t).unwrap();
    for (t, reason) in [
        ("{", "loads_damaged".to_string()),
        ("{\"format\": \"ids\"}", "not_loads".into()),
        (&text().replacen("\"version\": 1", "\"version\": 3", 1), "loads_newer".into()),
        (&text().replacen("\"case\":\"lc-1\"", "\"case\":\"lc-7\"", 1), "loads_damaged".into()),
        (&text().replacen("\"kn_m\":[", "\"kn_m\":[0,", 1), "loads_damaged".into()),
    ] {
        put(t);
        assert_eq!(why(s), reason, "{}", &t[..t.len().min(60)]);
    }
    // a kind of load that is not known yet, and fields that are not: the rest is read
    put(&text().replacen("\"kind\":\"height\"", "\"kind\":\"moment\",\"kn_m2\":1", 1));
    let r = loads(s, json!({}));
    assert_eq!((&r["skipped"], &r["model"]), (&json!(1), &json!("same")));

    // reckoned for another model, or for this one before it was edited
    put(&text().replacen(&text()[text().find("\"sha256\"").unwrap() + 9..][..12], "\"00000000000", 1));
    assert_eq!(loads(s, json!({}))["model"], "other");
    put(&text());
    assert_eq!(loads(s, json!({}))["model"], "same");
    let g = File::read().column("1/А");
    ok(json!({"op": "edit", "session": s, "action": "delete", "target": g}));
    let r = loads(s, json!({}));
    assert_eq!((&r["model"], &r["missing"]), (&json!("changed"), &json!([g])));
    let (r, _) = sent(s, json!({"mode": "way"}));
    assert_eq!(r["labels"].as_array().unwrap().iter().filter(|l| l["axes"] == "1/А" && l["id"].as_str().unwrap().starts_with("col-")).count(), 0);
    // the copy that is saved has the loads of the house it was made from, and they are of another model
    let copy = d.join("home.edited.ifc");
    ok(json!({"op": "save", "session": s, "path": copy}));
    let r = loads(open(&copy), json!({}));
    assert_eq!((&r["file"], &r["model"]), (&json!("home.loads.json"), &json!("other")));

    // given by hand, for a model that has none beside it
    std::fs::copy(fixture("sikkatu-house-b.ifc"), d.join("alone.ifc")).unwrap();
    let s = open(&d.join("alone.ifc"));
    assert_eq!(why(s), "loads_missing");
    let r = loads(s, json!({"with": {"text": text(), "name": "from mail.json"}}));
    assert_eq!((&r["file"], &r["model"]), (&json!("from mail.json"), &json!("same")));
    assert_eq!(loads(s, json!({"mode": "way"}))["labels"].as_array().unwrap().len(), 38);
    // a drawing has no loads
    let s = ok(json!({"op": "new_dxf", "name": "sheet"}))["session"].as_u64().unwrap();
    let (_, v) = ask(&json!({"op": "loads", "session": s}));
    assert_eq!(v["error"]["code"], "not_supported_for_format", "{v}");
}

/// The house with one more load case, which stands in for `lc-5`: twice as much as it, and never beside it.
fn with_another_snow(v: &mut Value) {
    let more = |a: &mut Value, k: f64| {
        let a = a.as_array_mut().unwrap();
        let x = a.last().unwrap().as_f64().unwrap() * k;
        a.push(json!(x));
    };
    v["version"] = json!(2);
    let mut other = v["cases"][4].clone();
    (other["id"], other["instead_of"], other["name"]) = (json!("lc-6"), json!("lc-5"), json!("Снег, больше на северном скате"));
    other["total_kn"] = json!(other["total_kn"].as_f64().unwrap() * 2.0);
    v["cases"].as_array_mut().unwrap().push(other);
    let first = v["combinations"][0].clone();
    for c in v["combinations"].as_array_mut().unwrap() {
        more(&mut c["factors"], 0.0);
    }
    // the first combination once more, with the other snow
    let mut c = first;
    c["id"] = json!("cmb-other");
    let snow = c["factors"][4].take();
    c["factors"][4] = json!(0.0);
    c["factors"].as_array_mut().unwrap().push(snow);
    v["combinations"].as_array_mut().unwrap().push(c);
    for p in v["passes"].as_array_mut().unwrap() {
        more(&mut p["kn"], 2.0);
    }
    for (_, p) in v["elements"].as_object_mut().unwrap() {
        more(&mut p["kn"], 2.0);
    }
}

#[test]
fn snow_that_lies_in_two_ways_lies_there_once() {
    let _g = setup();
    let d = DIR.get().unwrap().join("snow");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(fixture("sikkatu-house-b.ifc"), d.join("home.ifc")).unwrap();
    let before = File::read();
    let mut v = before.0.clone();
    with_another_snow(&mut v);
    std::fs::write(d.join("home.loads.json"), v.to_string()).unwrap();
    let s = open(&d.join("home.ifc"));
    let was = loads(house(), json!({}));
    let r = loads(s, json!({}));
    assert_eq!((&r["total_kn"], &r["at_piles_kn"], &r["adds_up"]), (&was["total_kn"], &was["at_piles_kn"], &json!(true)));
    assert_eq!((&r["cases"][4]["instead_of"], &r["cases"][5]["instead_of"]), (&Value::Null, &json!("lc-5")));
    // nothing is chosen: the first of the two
    let factors = |more: Value| loads(s, more)["factors"].clone();
    assert_eq!(factors(json!({"mode": "bear"})), json!([1.0, 1.0, 1.0, 1.0, 1.0, 0.0]));
    // the other one instead of it: nothing is switched off by that, and a pile is held against its worst
    let other = json!(["lc-1", "lc-2", "lc-3", "lc-4", "lc-6"]);
    assert_eq!(factors(json!({"mode": "bear", "cases": other})), json!([1.0, 1.0, 1.0, 1.0, 0.0, 1.0]));
    let column = before.column("1/А");
    near(&loads(s, json!({"of": column, "cases": other}))["kn"], before.kn(&column, &[1.0, 1.0, 1.0, 1.0, 2.0]), 0.02);
    // a combination knows which of them it has, whatever the cases are called
    let k = loads(s, json!({"mode": "bear", "combination": "cmb-other"}))["factors"].clone();
    assert_eq!((&k[4], k[5].as_f64().unwrap() > 0.0), (&json!(0.0), true));
    let k = loads(s, json!({"mode": "bear", "combination": "cmb-other", "cases": ["lc-5", "lc-6"]}))["factors"].clone();
    assert_eq!((&k[0], &k[4], k[5].as_f64().unwrap() > 0.0), (&json!(0.0), &json!(0.0), true));
    // both of them at once is no load that there can be
    assert_eq!(no(json!({"op": "loads", "session": s, "mode": "bear", "cases": ["lc-1", "lc-5", "lc-6"]})), "loads_cases_apart");
    // it stands in for a case that is not there
    std::fs::write(d.join("home.loads.json"), v.to_string().replace("\"instead_of\":\"lc-5\"", "\"instead_of\":\"lc-9\"")).unwrap();
    assert_eq!(no(json!({"op": "loads", "session": s})), "loads_damaged");
}
