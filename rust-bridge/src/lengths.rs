// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C18.6: a length of a request of an IFC model is a number in metres (as before) or a text with its unit:
//! `"1800 мм"`, `"180 см"`, `"1,8 м"`, `"1.8m"`, `"1800mm"`. One function reads them all; replies stay in metres.
//!
//! Which values are lengths is said by the name of their key ([`LENGTH_KEYS`]): `at`, `width`, `size`, `path` ...
//! anywhere in the request, also inside `params`, `edits` and `shape`. Angles (`rotation`, `deg`), ratios (`slope`)
//! and names are never touched, and a GUID never reads as a length.
use serde_json::{Map, Value};

use crate::refusal::Refusal;
use crate::view::ApiErr;

/// Keys whose numbers are lengths in metres (points and sizes count: every number in them is a length).
pub const LENGTH_KEYS: &[&str] = &[
    "at", "start", "end", "size", "points", "path", "outline", "width", "height", "thickness", "depth", "length",
    "sill", "elevation", "base", "z", "x", "y", "dx", "dy", "dz", "along", "snap", "tol", "diameter",
    "branch_diameter", "bend_radius", "radius", "about", "by", "offset", "clearance", "join_tol",
    "insulation", "door_approach",
];

/// Metres in one of the unit `u` (lower case, without spaces); `None` for a unit that is not a length.
fn unit_metres(u: &str) -> Option<f64> {
    Some(match u {
        "" | "m" | "м" | "米" | "metre" | "meter" | "metres" | "meters" => 1.0,
        "mm" | "мм" | "毫米" | "millimetre" | "millimeter" | "millimetres" | "millimeters" => 0.001,
        "cm" | "см" | "厘米" | "centimetre" | "centimeter" | "centimetres" | "centimeters" => 0.01,
        "dm" | "дм" | "分米" | "decimetre" | "decimeter" => 0.1,
        "km" | "км" | "公里" | "千米" | "kilometre" | "kilometer" => 1000.0,
        "in" | "inch" | "inches" | "\"" | "дюйм" => 0.0254,
        "ft" | "foot" | "feet" | "'" | "фут" => 0.3048,
        _ => return None,
    })
}

/// A length written as text, in metres: a number (`,` or `.` before the decimals) and an optional unit, spaces
/// anywhere between. No unit means metres. `None` when the text is not a length.
pub fn parse_length(text: &str) -> Option<f64> {
    let t = text.trim();
    let split = t
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *c == ',' || ((*c == '-' || *c == '+') && *i == 0)))
        .map(|(i, _)| i)
        .unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    if num.is_empty() || num.matches([',', '.']).count() > 1 {
        return None;
    }
    let x: f64 = num.replace(',', ".").parse().ok()?;
    let u: String = unit.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let k = unit_metres(u.trim_end_matches('.'))?;
    let m = x * k;
    m.is_finite().then_some(m)
}

/// A text that someone meant as a number: it starts with a digit, a sign or a point.
fn looks_numeric(s: &str) -> bool {
    s.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ','))
}

/// Every length given as text in `v` becomes a number of metres. True when something changed; a text under a length
/// key that starts like a number but is not a length is a refusal that names the key.
pub fn normalize(v: &mut Value) -> Result<bool, ApiErr> {
    let mut changed = false;
    walk(v, None, &mut changed)?;
    Ok(changed)
}

fn walk(v: &mut Value, key: Option<&str>, changed: &mut bool) -> Result<(), ApiErr> {
    match v {
        Value::Object(o) => walk_object(o, changed),
        Value::Array(a) => {
            for x in a.iter_mut() {
                walk(x, key, changed)?;
            }
            Ok(())
        }
        Value::String(s) if key.is_some() && looks_numeric(s) => {
            let k = key.unwrap_or_default();
            match parse_length(s) {
                Some(m) => {
                    *v = Value::from(m);
                    *changed = true;
                    Ok(())
                }
                None => Err(Refusal::bad(
                    "param_not_length",
                    format!("\"{k}\": \"{s}\" is not a length: give metres (1.8) or a text like \"1800 мм\", \"180 cm\", \"1,8 м\""),
                )
                .param(k)
                .into()),
            }
        }
        _ => Ok(()),
    }
}

fn walk_object(o: &mut Map<String, Value>, changed: &mut bool) -> Result<(), ApiErr> {
    for (k, x) in o.iter_mut() {
        let length = LENGTH_KEYS.contains(&k.as_str());
        match x {
            Value::Object(_) => walk(x, None, changed)?,
            Value::Array(_) | Value::String(_) if length => walk(x, Some(k.as_str()), changed)?,
            // a list under another key may hold objects with lengths (layers, openings, edits of a batch)
            Value::Array(a) => {
                for y in a.iter_mut().filter(|y| y.is_object()) {
                    walk(y, None, changed)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_spellings_of_the_spec_read_as_metres() {
        for (t, m) in [
            ("1800 мм", 1.8),
            ("180 см", 1.8),
            ("1,8 м", 1.8),
            ("1.8m", 1.8),
            ("1800mm", 1.8),
            ("2", 2.0),
            ("-0.5 m", -0.5),
            ("1 800", f64::NAN),
            ("3 дм", 0.3),
            ("1500毫米", 1.5),
        ] {
            match parse_length(t) {
                Some(x) => assert!((x - m).abs() < 1e-12, "{t} -> {x}"),
                None => assert!(m.is_nan(), "{t} should read"),
            }
        }
        assert_eq!(parse_length("1,8,0 м"), None);
        assert_eq!(parse_length("2 футов"), None);
        assert_eq!(parse_length("abc"), None);
    }

    #[test]
    fn only_lengths_change() {
        let mut v = json!({"op": "edit", "action": "add_wall", "params": {"start": ["0 мм", "2"], "end": [5, "4,5 м"],
            "height": "2700 mm", "thickness": 0.2, "name": "1800 мм", "rotation": "90", "slope": "0.02",
            "shape": {"box": {"size": ["600 мм", "60 cm", 0.9]}}, "from": "2O2Fr$t4X7Zf8NOew3FLOH"}});
        assert!(normalize(&mut v).unwrap());
        let p = &v["params"];
        assert_eq!(p["start"], json!([0.0, 2.0]));
        assert_eq!(p["end"], json!([5, 4.5]));
        assert_eq!(p["height"], json!(2.7));
        assert_eq!(p["name"], json!("1800 мм"));
        assert_eq!(p["rotation"], json!("90"));
        assert_eq!(p["slope"], json!("0.02"));
        assert_eq!(p["from"], json!("2O2Fr$t4X7Zf8NOew3FLOH"));
        assert_eq!(p["shape"]["box"]["size"], json!([0.6, 0.6, 0.9]));
        let mut bad = json!({"params": {"width": "90 попугаев"}});
        let e = normalize(&mut bad).unwrap_err();
        assert!(e.1.contains("width"), "{e:?}");
        let mut batch = json!({"op": "edit_batch", "edits": [{"action": "move", "params": {"dx": "50 см"}}]});
        assert!(normalize(&mut batch).unwrap());
        assert_eq!(batch["edits"][0]["params"]["dx"], json!(0.5));
    }
}
