// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Exchange with an outside program (С4): the `show` queue. An outside program asks the app to show an element of a
//! file (`show`). When the screen of the app is on, the request is handed to it at once; otherwise it waits (the last
//! one for each folder) and the list of folders marks it. The app reads the queue; nothing here starts a screen.
//!
//! The state is in this process only and is lost with it, like the sessions.
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::edit::now_iso;
use crate::view::ApiErr;

/// Requests that wait and requests for the screen to take, at most this many of each.
const MAX_QUEUED: usize = 64;

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

#[derive(Clone, Debug)]
pub struct ShowReq {
    pub file: String,
    pub select: Option<String>,
    pub highlight: Vec<String>,
    pub isolate: Vec<String>,
    /// What the model is to be coloured by: `color_by`, `scale`, `values` and `no_value` as `view` takes them.
    pub look: Option<Value>,
    pub at: String,
}

impl ShowReq {
    fn json(&self) -> Value {
        let mut out =
            json!({"file": self.file, "folder": folder_of(&self.file), "select": self.select, "highlight": self.highlight, "isolate": self.isolate, "at": self.at});
        if let Some(look) = &self.look {
            out["look"] = look.clone();
        }
        out
    }
}

#[derive(Default)]
struct State {
    /// The activity of the app is on the screen.
    foreground: bool,
    /// Requests that came while it was not: the latest one for each folder.
    pending: Vec<ShowReq>,
    /// Requests that came while it was, not yet taken by the screen.
    ready: Vec<ShowReq>,
    /// Which build of the app this is, once the app has said it.
    build: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// The folder of a file name (`house-1/model.ifc` -> `house-1`); empty for a loose file.
pub fn folder_of(file: &str) -> &str {
    file.split_once('/').map(|x| x.0).unwrap_or("")
}

fn strings(v: &Value, key: &str) -> Result<Vec<String>, ApiErr> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => {
            if a.len() > 10_000 {
                return Err(err("bad_args", format!("\"{key}\" holds at most 10000 ids")));
            }
            a.iter()
                .map(|x| x.as_str().map(str::to_string).ok_or_else(|| err("bad_args", format!("\"{key}\" is a list of GlobalIds or handles"))))
                .collect()
        }
        Some(_) => Err(err("bad_args", format!("\"{key}\" is a list of GlobalIds or handles"))),
    }
}

/// At most so many `values` go to the screen with one request (Android limits what a screen is started with); more of them
/// belong into the model as a property.
const MOST_VALUES: usize = 5000;

/// The colours that a `show` asks for, checked as far as that goes without the model.
fn look_of(v: &Value) -> Result<Option<Value>, ApiErr> {
    let of = |k: &str| v.get(k).filter(|x| !x.is_null());
    // the loads of the house and the results of its calculation over the model have colours of their own
    for (k, parse) in [("loads", (|l| crate::loads::Ask::parse(l).map(|_| ())) as fn(&Value) -> Result<(), ApiErr>), ("results", |r| crate::results::Ask::parse(r).map(|_| ()))] {
        if let Some(l) = of(k) {
            parse(l)?;
            return Ok(Some(json!({ k: if l.is_string() { json!({ "mode": l }) } else { l.clone() } })));
        }
    }
    let Some(by) = of("color_by") else {
        return match ["scale", "values", "no_value"].iter().find(|k| of(k).is_some()) {
            Some(k) => Err(err("bad_args", format!("\"{k}\" goes with \"color_by\""))),
            None => Ok(None),
        };
    };
    let known = |s: &str| ["class", "storey", "model", "none", "values"].contains(&s) || s.starts_with("property:") || s.starts_with("measure:");
    if !by.as_str().is_some_and(known) {
        return Err(err("bad_args", "color_by must be class, storey, model, none, property:<Pset.Name>, measure:<size> or values"));
    }
    crate::scale::Asked::parse(of("scale"))?;
    if by == "values" {
        let list = of("values").and_then(|x| x.as_object()).filter(|o| !o.is_empty()).ok_or_else(|| err("bad_args", "color_by \"values\" needs \"values\": {GlobalId: number or text, ...}"))?;
        if list.len() > MOST_VALUES {
            return Err(err("bad_args", format!("\"values\" holds at most {MOST_VALUES} elements here: write more of them into the model as a property")));
        }
        if !list.values().all(|x| x.is_number()) && !list.values().all(|x| x.is_string()) {
            return Err(err("bad_args", "\"values\" are numbers, or all of them texts"));
        }
    }
    let mut out = json!({"color_by": by});
    for k in ["scale", "values", "no_value"] {
        if let Some(x) = of(k) {
            out[k] = x.clone();
        }
    }
    Ok(Some(out))
}

/// `{"op":"show","file":"FOLDER/NAME","select":"GUID or handle","highlight":[..],"isolate":[..]}`, and `color_by` with
/// what belongs to it when the model is to be coloured. The file must
/// exist (the caller checks that: `exists`).
pub fn show(v: &Value, exists: bool) -> Result<Value, ApiErr> {
    let file = v.get("file").and_then(|x| x.as_str()).ok_or_else(|| err("bad_args", "show needs \"file\""))?.to_string();
    if !exists {
        return Err(err("not_found", format!("no such file: {file}")));
    }
    let select = match v.get("select") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err(err("bad_args", "\"select\" is one GlobalId or handle")),
    };
    let req = ShowReq { file, select, highlight: strings(v, "highlight")?, isolate: strings(v, "isolate")?, look: look_of(v)?, at: now_iso() };
    Ok(with(|st| {
        if st.foreground {
            st.ready.push(req);
            if st.ready.len() > MAX_QUEUED {
                st.ready.remove(0);
            }
            json!({"shown": true})
        } else {
            // the latest request for a folder replaces the earlier one
            st.pending.retain(|p| folder_of(&p.file) != folder_of(&req.file));
            st.pending.push(req);
            if st.pending.len() > MAX_QUEUED {
                st.pending.remove(0);
            }
            json!({"shown": false, "pending": true})
        }
    }))
}

/// `show_pending`: the requests that wait, for the marks in the list of folders. Nothing is removed.
pub fn pending() -> Value {
    with(|st| json!({"pending": st.pending.iter().map(ShowReq::json).collect::<Vec<_>>()}))
}

/// `show_take`: the requests for the screen, taken out of the queue. `{"pending": true}` takes the waiting ones too;
/// `{"file": "F"}` takes the waiting request for that file only.
pub fn take(v: &Value) -> Value {
    let all = v.get("pending").and_then(|x| x.as_bool()).unwrap_or(false);
    let file = v.get("file").and_then(|x| x.as_str());
    with(|st| {
        let mut out: Vec<ShowReq> = std::mem::take(&mut st.ready);
        if all {
            out.extend(std::mem::take(&mut st.pending));
        } else if let Some(f) = file {
            let (mine, rest): (Vec<ShowReq>, Vec<ShowReq>) = std::mem::take(&mut st.pending).into_iter().partition(|p| p.file == f);
            st.pending = rest;
            out.extend(mine);
        }
        json!({"requests": out.iter().map(ShowReq::json).collect::<Vec<_>>()})
    })
}

/// `ui_state {"foreground"?: bool, "build"?: "v1.5.0 + 2 · f3e3c2d"}`: the app tells whether its activity is on the
/// screen, and which build of it this is.
pub fn set_state(v: &Value) -> Result<Value, ApiErr> {
    let on = v.get("foreground").and_then(|x| x.as_bool());
    let build = v.get("build").and_then(|x| x.as_str());
    if on.is_none() && build.is_none() {
        return Err(err("bad_args", "ui_state needs \"foreground\": true or false"));
    }
    Ok(with(|st| {
        st.foreground = on.unwrap_or(st.foreground);
        if let Some(b) = build {
            st.build = Some(b.to_string()).filter(|b| !b.is_empty());
        }
        json!({"foreground": st.foreground, "build": st.build})
    }))
}

/// Which build of the app this is, when the app has said it: programs that use the core alone have none.
pub fn build() -> Option<String> {
    with(|st| st.build.clone())
}

/// Forget everything (the tests).
pub fn reset() {
    with(|st| *st = State::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as TestLock;

    // the state is global: the tests of this module take turns
    static ONE_AT_A_TIME: TestLock<()> = TestLock::new(());

    fn req(file: &str) -> Value {
        json!({"op": "show", "file": file, "select": "G1", "highlight": ["G1", "G2"]})
    }

    #[test]
    fn show_queue_waits_while_the_screen_is_off_and_is_empty_after_reading() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let r = show(&req("house-1/model.ifc"), true).unwrap();
        assert_eq!(r, json!({"shown": false, "pending": true}));
        // reading the marks does not take the request away
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 1);
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 1);
        assert_eq!(pending()["pending"][0]["folder"], "house-1");
        // the screen takes what is for it: nothing yet
        assert_eq!(take(&json!({}))["requests"].as_array().unwrap().len(), 0);
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 1);
        // asking for the waiting ones takes them, and then the queue is empty
        let got = take(&json!({"pending": true}));
        assert_eq!(got["requests"].as_array().unwrap().len(), 1);
        assert_eq!(got["requests"][0]["select"], "G1");
        assert_eq!(got["requests"][0]["highlight"], json!(["G1", "G2"]));
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 0);
        assert_eq!(take(&json!({"pending": true}))["requests"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn a_request_can_bring_colours() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let look = json!({"color_by": "values", "values": {"G1": 0.4, "G2": 1.2}, "scale": {"title": "Use", "limit": 1}});
        let mut r = req("h/model.ifc");
        for (k, x) in look.as_object().unwrap() {
            r[k] = x.clone();
        }
        show(&r, true).unwrap();
        assert_eq!(pending()["pending"][0]["look"], look);
        show(&req("h/model.ifc"), true).unwrap();
        assert!(pending()["pending"][0].get("look").is_none());
        for wrong in [
            json!({"color_by": "rainbow"}), json!({"color_by": 1}), json!({"color_by": "values"}), json!({"color_by": "values", "values": {}}),
            json!({"color_by": "values", "values": {"G1": 1, "G2": "x"}}), json!({"color_by": "property:A.B", "scale": {"limit": -1}}),
            json!({"scale": {"limit": 1}}),
            json!({"color_by": "values", "values": (0..=MOST_VALUES).map(|i| (i.to_string(), json!(i))).collect::<serde_json::Map<_, _>>()}),
        ] {
            let mut r = req("h/model.ifc");
            for (k, x) in wrong.as_object().unwrap() {
                r[k] = x.clone();
            }
            assert_eq!(show(&r, true).unwrap_err().0, "bad_args");
        }
        reset();
    }

    #[test]
    fn the_latest_request_for_a_folder_replaces_the_earlier_one() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        show(&req("a/one.ifc"), true).unwrap();
        show(&req("b/two.ifc"), true).unwrap();
        show(&req("a/three.ifc"), true).unwrap();
        let p = pending();
        let files: Vec<&str> = p["pending"].as_array().unwrap().iter().map(|x| x["file"].as_str().unwrap()).collect();
        assert_eq!(files, vec!["b/two.ifc", "a/three.ifc"]);
        // one waiting request is taken by its file
        let got = take(&json!({"file": "b/two.ifc"}));
        assert_eq!(got["requests"].as_array().unwrap().len(), 1);
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn with_the_screen_on_the_request_goes_to_it_at_once() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        set_state(&json!({"foreground": true})).unwrap();
        assert_eq!(show(&req("house-1/model.ifc"), true).unwrap(), json!({"shown": true}));
        assert_eq!(pending()["pending"].as_array().unwrap().len(), 0);
        let got = take(&json!({}));
        assert_eq!(got["requests"].as_array().unwrap().len(), 1);
        assert_eq!(take(&json!({}))["requests"].as_array().unwrap().len(), 0);
        set_state(&json!({"foreground": false})).unwrap();
        reset();
    }

    #[test]
    fn a_request_names_a_file_that_exists_and_ids_that_are_text() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        assert_eq!(show(&req("x/y.ifc"), false).unwrap_err().0, "not_found");
        assert_eq!(show(&json!({"op": "show"}), true).unwrap_err().0, "bad_args");
        assert_eq!(show(&json!({"file": "a.ifc", "highlight": [1]}), true).unwrap_err().0, "bad_args");
        assert_eq!(show(&json!({"file": "a.ifc", "select": 5}), true).unwrap_err().0, "bad_args");
        assert_eq!(set_state(&json!({})).unwrap_err().0, "bad_args");
    }
}
