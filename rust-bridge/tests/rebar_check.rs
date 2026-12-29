// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `rebar_check`: a frame whose reinforcement is right has no finding, and for every code there is the same frame spoilt in one
//! place, where that code alone is found.
mod rebar_frame;

use rebar_frame::{frame, Frame};
use serde_json::{json, Value};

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

/// A house of another country names its steel and concrete its own way; the class of the code stands beside the name, or the request
/// says it. Then a lap is judged by the strength, as it is for the same house with the names of the code.
#[test]
fn a_lap_is_judged_by_the_class_that_stands_beside_the_name() {
    let needs = |steel: &'static str, concrete: &'static str, more: Value| {
        let mut f = frame();
        (f.steel, f.concrete) = (steel, concrete);
        // both lower bars of the beam are joined in one place
        for (i, y) in [-0.114, 0.114].into_iter().enumerate() {
            f.row("beam lower")[i].axis = vec![[-0.17, y, 2.536], [3.075, y, 2.536]];
            f.add(Some("Beam"), 0.016, vec![[2.925, 0.86 * y, 2.536], [6.17, 0.86 * y, 2.536]]);
        }
        let mut q = json!({"norm": "sp63", "codes": ["lap"]});
        q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        f.check(q)["findings"][0]["needs"].as_f64().unwrap()
    };
    let own = needs("A400", "'Concrete B25',$,$", json!({}));
    assert!(own > 330.0, "{own}");
    assert_eq!(needs("SD40", "'fc'' 240 ksc','B25','concrete'", json!({"steels": {"SD40": "A400"}})), own);
    // of a steel that nobody knows only the least length is asked for: 20 diameters
    assert_eq!(needs("SD40", "'fc'' 240 ksc','B25','concrete'", json!({})), 320.0);
}
