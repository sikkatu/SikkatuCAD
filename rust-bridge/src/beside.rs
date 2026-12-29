// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What SIKKATU reckons of a house and writes beside its model as files of their own: the loads (`loads.rs`) and the
//! results of the calculation (`results.rs`). Here is what the two have in common: how the file is found and kept, the
//! load cases and their combinations, and the fields that a request picks among them with.
//!
//! Points come in millimetres of the model and are metres here, forces are kN. Fields that are not known are passed over.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::raster::camera::V3;
use crate::refusal::Refusal;

/// Tonnes are forces to whoever builds: `kN / 9.81`.
pub const G: f64 = 9.81;
const MOST_BYTES: u64 = 64 << 20;
/// The most sheets that are looked for beside a model.
const MOST_SHEETS: usize = 400;

// ------------------------------------------------------------------ load cases

#[derive(Clone, Debug)]
pub struct Case {
    pub id: String,
    pub name: String,
    pub permanent: bool,
    pub gamma_f: f64,
    pub source: String,
    pub total_kn: f64,
    /// The numbers that the loads are made with: `{text, source, value, per}`, as they are.
    pub values: Vec<Value>,
    /// The case in whose place this one stands, never beside it: snow lies on a roof in one way at a time.
    pub instead_of: Option<String>,
}

impl Case {
    /// What the cases have in common of which only one acts at a time: the id of the case that they stand in for.
    pub fn root(&self) -> &str {
        self.instead_of.as_deref().unwrap_or(&self.id)
    }
}

/// Everything that lies on a house at the same time, without factors: a case that stands in for another one is left out.
pub fn together(cases: &[Case]) -> Vec<f64> {
    cases.iter().map(|c| if c.instead_of.is_some() { 0.0 } else { 1.0 }).collect()
}

#[derive(Clone, Debug)]
pub struct Combination {
    pub id: String,
    /// What it is for and what acts in it, in words; a file of before has none.
    pub name: Option<String>,
    /// `ULS`: strength, `SLS`: deflections and cracks.
    pub state: String,
    /// `full`, `long`.
    pub duration: String,
    pub factors: Vec<f64>,
    pub total_kn: f64,
}

/// `sum of kn[i] * factors[i]`.
pub fn sum(kn: &[f64], factors: &[f64]) -> f64 {
    kn.iter().zip(factors).map(|(a, b)| a * b).sum()
}

// ------------------------------------------------------------------ reading

/// Reads the fields of one object and says where in the file something is amiss. `of`: `loads` or `results`.
pub struct At<'a> {
    pub v: &'a Value,
    pub path: String,
    pub of: &'static str,
}

impl<'a> At<'a> {
    pub fn no(&self, key: &str, what: &str) -> ApiErr {
        Refusal::bad(&format!("{}_damaged", self.of), format!("the file of {} is damaged: {}{key} is not {what}", self.of, self.path)).param(self.of).into()
    }

    pub fn text(&self, key: &str) -> Result<String, ApiErr> {
        self.v[key].as_str().map(str::to_string).ok_or_else(|| self.no(key, "a text"))
    }

    pub fn maybe(&self, key: &str) -> Option<String> {
        self.v[key].as_str().filter(|t| !t.is_empty()).map(str::to_string)
    }

    pub fn number(&self, key: &str) -> Result<f64, ApiErr> {
        self.v[key].as_f64().filter(|x| x.is_finite()).ok_or_else(|| self.no(key, "a number"))
    }

    pub fn list(&self, key: &str) -> Result<Vec<At<'a>>, ApiErr> {
        let a = self.v[key].as_array().ok_or_else(|| self.no(key, "a list"))?;
        Ok(a.iter().enumerate().map(|(i, v)| At { v, path: format!("{}{key}[{i}].", self.path), of: self.of }).collect())
    }

    /// The members of an object, by their names.
    pub fn members(&self, key: &str) -> Result<Vec<(String, At<'a>)>, ApiErr> {
        let o = self.v[key].as_object().ok_or_else(|| self.no(key, "an object by GlobalId"))?;
        Ok(o.iter().map(|(k, v)| (k.clone(), At { v, path: format!("{}{key}.{k}.", self.path), of: self.of })).collect())
    }

    pub fn numbers(&self, key: &str, n: usize) -> Result<Vec<f64>, ApiErr> {
        self.numbers_of(&self.v[key], key, n)
    }

    pub fn numbers_of(&self, v: &Value, key: &str, n: usize) -> Result<Vec<f64>, ApiErr> {
        let all = v.as_array().and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>());
        all.filter(|l| l.len() == n).ok_or_else(|| self.no(key, &format!("{n} numbers")))
    }

    /// `rows` lists of `n` numbers each: by load cases and then by places.
    pub fn table(&self, key: &str, rows: usize, n: usize) -> Result<Vec<Vec<f64>>, ApiErr> {
        let a = self.rows(key, rows)?;
        a.iter().map(|r| self.numbers_of(r, key, n)).collect()
    }

    /// The same of vectors `[x, y, up]`.
    pub fn vectors(&self, key: &str, rows: usize, n: usize) -> Result<Vec<Vec<V3>>, ApiErr> {
        let one = |v: &Value| self.numbers_of(v, key, 3).map(|p| [p[0], p[1], p[2]]);
        let row = |r: &Value| match r.as_array().filter(|r| r.len() == n) {
            Some(r) => r.iter().map(one).collect(),
            None => Err(self.no(key, &format!("{n} vectors [x, y, up]"))),
        };
        self.rows(key, rows)?.iter().map(row).collect()
    }

    fn rows(&self, key: &str, rows: usize) -> Result<&'a Vec<Value>, ApiErr> {
        self.v[key].as_array().filter(|a| a.len() == rows).ok_or_else(|| self.no(key, &format!("{rows} lists, one for each load case")))
    }

    pub fn point(&self, v: &Value, key: &str) -> Result<V3, ApiErr> {
        let of = || {
            let a = v.as_array().filter(|a| a.len() == 3)?;
            let p = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
            p.iter().all(|x| x.is_finite() && x.abs() <= 1e7).then(|| p.map(|x| x / 1000.0))
        };
        of().ok_or_else(|| self.no(key, "a point [x, y, z] in millimetres"))
    }

    pub fn points(&self, v: &Value, key: &str) -> Result<Vec<V3>, ApiErr> {
        v.as_array().ok_or_else(|| self.no(key, "a list of points"))?.iter().map(|p| self.point(p, key)).collect()
    }

    pub fn cases(&self) -> Result<Vec<Case>, ApiErr> {
        let mut out = Vec::new();
        for c in self.list("cases")? {
            out.push(Case {
                id: c.text("id")?,
                name: c.text("name")?,
                permanent: c.v["nature"] == "permanent",
                gamma_f: c.number("gamma_f")?,
                source: c.maybe("source").unwrap_or_default(),
                total_kn: c.number("total_kn")?,
                values: c.v["values"].as_array().cloned().unwrap_or_default(),
                instead_of: c.maybe("instead_of"),
            });
        }
        if out.is_empty() {
            return Err(self.no("cases", "a list of load cases"));
        }
        // it stands in for a case that is there and stands for itself
        let own: Vec<&str> = out.iter().filter(|c| c.instead_of.is_none()).map(|c| c.id.as_str()).collect();
        if let Some(i) = out.iter().position(|c| !own.contains(&c.root())) {
            return Err(self.no(&format!("cases[{i}].instead_of"), "the id of another load case"));
        }
        Ok(out)
    }

    pub fn combinations(&self, cases: usize) -> Result<Vec<Combination>, ApiErr> {
        let one = |c: &At| {
            Ok(Combination { id: c.text("id")?, name: c.maybe("name"), state: c.text("state")?, duration: c.text("duration")?, factors: c.numbers("factors", cases)?, total_kn: c.number("total_kn")? })
        };
        self.list("combinations")?.iter().map(one).collect()
    }
}

// ------------------------------------------------------------------ the file beside the model

/// A file that lies beside a model.
pub trait Beside: Sized {
    /// `loads`: the file is `house.loads.json`, and this is its name in requests and refusals.
    const WHAT: &'static str;
    fn read(bytes: &[u8]) -> Result<Self, ApiErr>;
    /// Of the model that it was reckoned for.
    fn sha256(&self) -> &str;
    /// Said when there is none.
    fn missing() -> &'static str;
    /// Said when SIKKATU has left it out and tells why.
    fn left_out(why: &str) -> String;
}

/// The file that a session has: found beside its model, or given by whoever asked.
pub struct Held<T> {
    pub file: Arc<T>,
    /// What it is called.
    pub name: String,
    /// Where it was found, and its length and time then; none: it was given.
    found: Option<(PathBuf, (u64, u128))>,
}

/// `house.loads.json` beside `house.ifc`. An edited copy (`house.edited.ifc`, `house.edited-2.ifc`) has the file of the
/// house it was made from, when it has none of its own.
pub fn path_of(model: &str, what: &str) -> Option<PathBuf> {
    stems_of(model).into_iter().map(|s| Path::new(model).with_file_name(format!("{s}.{what}.json"))).find(|f| f.is_file())
}

/// The name of the model without its end, and that of the model it is an edited copy of.
fn stems_of(model: &str) -> Vec<&str> {
    let Some(stem) = Path::new(model).file_stem().and_then(|s| s.to_str()) else { return Vec::new() };
    let source = stem.rsplit_once(".edited").filter(|(_, n)| n.is_empty() || n.strip_prefix('-').is_some_and(|n| n.parse::<u32>().is_ok())).map(|x| x.0);
    [Some(stem), source].into_iter().flatten().collect()
}

/// The sheets that lie with a model, in their order: drawings whose names begin with a letter and a number (`A-01_plan.dxf`), in
/// the folder `drawings` beside it, or right beside it when there is none.
pub fn sheets_of(model: &str) -> Vec<PathBuf> {
    let Some(folder) = Path::new(model).parent() else { return Vec::new() };
    let of = |dir: PathBuf| -> Vec<PathBuf> {
        let named = |f: &PathBuf| {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // the sheets of a set of ours have the mark of the set before the number
            name.to_lowercase().ends_with(".dxf") && crate::sheet::set::letter_of(&name).is_some_and(|l| name.to_ascii_uppercase().starts_with(&crate::sheet::set::called_by(l)))
        };
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).filter(named).collect();
        out.sort();
        out.truncate(MOST_SHEETS);
        out
    };
    let inside = of(folder.join("drawings"));
    if inside.is_empty() { of(folder.to_path_buf()) } else { inside }
}

/// What SIKKATU says of the files that it has written, beside the model that is one of them.
fn manifest_of(model: &str) -> Option<Value> {
    let path = Path::new(model).with_file_name("manifest.json");
    std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= 4 << 20)?;
    serde_json::from_slice(&std::fs::read(&path).ok()?).ok()
}

/// The name of the file that a row of the manifest is about.
fn name_in(v: &Value) -> Option<String> {
    v["path"].as_str().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().into_owned())
}

/// Why SIKKATU has not put the file beside the model, when it says so: `manifest.json` lies there too.
fn why_none<T: Beside>(model: &str) -> Option<ApiErr> {
    let what = T::WHAT;
    let v = manifest_of(model)?;
    let name = name_in;
    let stems = stems_of(model);
    if let Some(o) = v["left_out"].as_array()?.iter().find(|o| name(o).is_some_and(|n| stems.iter().any(|s| n == format!("{s}.{what}.json")))) {
        let why = o["message"].as_str().filter(|m| !m.trim().is_empty()).or(o["code"].as_str())?;
        return Some(Refusal::new("not_found", &format!("{what}_left_out"), T::left_out(why)).param(what).details(json!({ "code": o["code"], "message": o["message"] })).into());
    }
    // a house that is in the manifest and was never calculated
    let known = v["files"].as_array()?.iter().any(|f| name(f).is_some_and(|n| stems.iter().any(|s| n == format!("{s}.ifc"))));
    (known && what == "results" && v.get("run_id").is_some_and(Value::is_null)).then(|| Refusal::new("not_found", "results_not_run", "SIKKATU has not calculated this house yet").param(what).into())
}

/// The bars of the house that its model has not, when SIKKATU says so in `manifest.json`: `stirrups` or `all`, and why.
pub fn bars_left_out(model: &str) -> Option<Value> {
    let v = manifest_of(model)?;
    let stems = stems_of(model);
    let mine = |o: &Value| name_in(o).is_some_and(|n| stems.iter().any(|s| n == format!("{s}.ifc")));
    if let Some(o) = v["left_out"].as_array().into_iter().flatten().find(|o| o["part"] == "rebar" && mine(o)) {
        return Some(json!({"what": "all", "code": o["code"], "message": o["message"]}));
    }
    if !v["files"].as_array()?.iter().any(mine) {
        return None;
    }
    match v["options"]["rebar"].as_str()? {
        "main" => Some(json!({"what": "stirrups"})),
        "none" => Some(json!({"what": "all"})),
        _ => None,
    }
}

/// The file for the model read from `model`; what `held` has is taken when it is still the same one.
pub fn of<T: Beside>(held: &mut Option<Held<T>>, model: &str) -> Result<Arc<T>, ApiErr> {
    if let Some(h) = held.as_ref().filter(|h| h.found.is_none()) {
        return Ok(Arc::clone(&h.file));
    }
    let Some(path) = path_of(model, T::WHAT) else {
        *held = None;
        if let Some(why) = why_none::<T>(model) {
            return Err(why);
        }
        return Err(Refusal::new("not_found", &format!("{}_missing", T::WHAT), T::missing()).param(T::WHAT).into());
    };
    let stamp = crate::file_stamp(&path.to_string_lossy());
    if let Some(h) = held.as_ref().filter(|h| h.found.as_ref().is_some_and(|f| f.0 == path && f.1 == stamp)) {
        return Ok(Arc::clone(&h.file));
    }
    *held = None;
    let file = Arc::new(T::read(&bytes_of::<T>(&path)?)?);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    *held = Some(Held { file: Arc::clone(&file), name, found: Some((path, stamp)) });
    Ok(file)
}

pub fn bytes_of<T: Beside>(path: &Path) -> Result<Vec<u8>, ApiErr> {
    let size = std::fs::metadata(path).map_err(|e| ("io".to_string(), format!("read: {e}")))?.len();
    if size > MOST_BYTES {
        return Err(Refusal::bad(&format!("not_{}", T::WHAT), format!("this file is too large for a file of {}", T::WHAT)).param(T::WHAT).into());
    }
    std::fs::read(path).map_err(|e| ("io".to_string(), format!("read: {e}")))
}

/// A file that somebody gives instead of the one beside the model.
pub fn give<T: Beside>(held: &mut Option<Held<T>>, bytes: &[u8], name: &str) -> Result<(), ApiErr> {
    let file = Arc::new(T::read(bytes)?);
    *held = Some(Held { file, name: name.to_string(), found: None });
    Ok(())
}

// ------------------------------------------------------------------ what is asked for

/// The fields of `loads` or `results` of a request, before the file is known. A bare word is the mode.
pub struct Fields<'a> {
    pub v: std::borrow::Cow<'a, Value>,
    pub of: &'static str,
}

impl<'a> Fields<'a> {
    pub fn new(v: &'a Value, of: &'static str) -> Result<Fields<'a>, ApiErr> {
        let v = if v.is_string() { std::borrow::Cow::Owned(json!({ "mode": v })) } else { std::borrow::Cow::Borrowed(v) };
        let f = Fields { v, of };
        if f.v.is_object() { Ok(f) } else { Err(f.wrong("param_not_object", format!("\"{of}\" is an object with a \"mode\", or the mode alone"))) }
    }

    pub fn wrong(&self, reason: &str, msg: impl Into<String>) -> ApiErr {
        Refusal::bad(reason, msg).param(self.of).into()
    }

    pub fn word(&self, k: &str) -> Result<Option<String>, ApiErr> {
        match self.v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
            Some(_) => Err(self.wrong("param_not_text", format!("\"{}\": \"{k}\" is a text", self.of))),
        }
    }

    /// One of `all`; the first when nothing is said.
    pub fn one_of(&self, k: &str, all: &[&'static str]) -> Result<&'static str, ApiErr> {
        let Some(given) = self.word(k)? else { return Ok(all[0]) };
        all.iter().find(|a| **a == given).copied().ok_or_else(|| {
            Refusal::bad("param_unknown_value", format!("\"{}\": \"{k}\" is one of {}, not {given}", self.of, all.join(", "))).param(self.of).details(json!({ "one_of": all })).into()
        })
    }

    pub fn number(&self, k: &str, lo: f64, hi: f64) -> Result<Option<f64>, ApiErr> {
        match self.v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(x) => x.as_f64().filter(|x| (lo..=hi).contains(x)).map(Some).ok_or_else(|| self.wrong("param_out_of_range", format!("\"{}\": \"{k}\" is a number from {lo} to {hi}", self.of))),
        }
    }

    pub fn flag(&self, k: &str, otherwise: bool) -> bool {
        self.v.get(k).and_then(|x| x.as_bool()).unwrap_or(otherwise)
    }
}

/// Which load cases act, and with which factors.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Acting {
    /// Load cases that are on; none: all.
    pub cases: Option<Vec<String>>,
    pub combination: Option<String>,
}

impl Acting {
    pub fn parse(f: &Fields) -> Result<Acting, ApiErr> {
        let cases = match f.v.get("cases") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => {
                Some(a.iter().map(|x| x.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().ok_or_else(|| f.wrong("param_not_text", format!("\"{}\": \"cases\" are ids of load cases", f.of)))?)
            }
            Some(_) => return Err(f.wrong("param_not_array", format!("\"{}\": \"cases\" is a list of ids of load cases", f.of))),
        };
        Ok(Acting { cases, combination: f.word("combination")? })
    }

    /// The combination that is asked for, by its place.
    pub fn combination_of(&self, all: &[Combination], of: &str) -> Result<Option<usize>, ApiErr> {
        let Some(id) = &self.combination else { return Ok(None) };
        all.iter().position(|c| c.id == *id).map(Some).ok_or_else(|| {
            let ids: Vec<&str> = all.iter().map(|c| c.id.as_str()).collect();
            Refusal::new("not_found", &format!("{of}_no_combination"), format!("the {of} have no combination {id}")).param(of).details(json!({ "one_of": ids })).into()
        })
    }

    /// Whether nothing is switched off: of the cases that stand in for one another it is enough that one is on.
    pub fn whole(&self, cases: &[Case]) -> bool {
        self.cases.as_ref().is_none_or(|on| cases.iter().all(|c| cases.iter().any(|x| x.root() == c.root() && on.contains(&x.id))))
    }

    /// The factor of each case: of the combination, and 0 for a case that is off. A combination knows itself which of the
    /// cases that stand in for one another acts; without one it is the first, or the one that is asked for.
    pub fn factors(&self, cases: &[Case], combinations: &[Combination], of: &str) -> Result<Vec<f64>, ApiErr> {
        let combination = self.combination_of(combinations, of)?;
        let on: Vec<f64> = match &self.cases {
            None if combination.is_none() => together(cases),
            None => vec![1.0; cases.len()],
            Some(ids) => {
                if let Some(id) = ids.iter().find(|id| !cases.iter().any(|c| c.id == **id)) {
                    let all: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
                    return Err(Refusal::new("not_found", &format!("{of}_no_case"), format!("the {of} have no case {id}")).param(of).details(json!({ "one_of": all })).into());
                }
                let on: Vec<&Case> = cases.iter().filter(|c| ids.contains(&c.id)).collect();
                let twice = on.iter().enumerate().find_map(|(i, a)| on[..i].iter().find(|b| b.root() == a.root()).map(|b| (b, a)));
                if let Some((a, b)) = twice.filter(|_| combination.is_none()) {
                    let msg = format!("the load cases {} and {} never act together: one stands in for the other", a.id, b.id);
                    return Err(Refusal::bad(&format!("{of}_cases_apart"), msg).param(of).details(json!({ "cases": [a.id, b.id] })).into());
                }
                cases.iter().map(|c| if ids.contains(&c.id) { 1.0 } else { 0.0 }).collect()
            }
        };
        Ok(match combination {
            None => on,
            Some(c) => on.iter().zip(&combinations[c].factors).map(|(a, b)| a * b).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_found_beside_the_model_and_beside_its_edited_copies() {
        let d = std::env::temp_dir().join(format!("sikkatu-beside-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("house.loads.json"), "{}").unwrap();
        let of = |n: &str| path_of(d.join(n).to_str().unwrap(), "loads").map(|p| p.file_name().unwrap().to_str().unwrap().to_string());
        for n in ["house.ifc", "house.edited.ifc", "house.edited-2.ifc"] {
            assert_eq!(of(n).as_deref(), Some("house.loads.json"), "{n}");
        }
        for n in ["other.ifc", "house.editedx.ifc", "house.edited-x.ifc", "house-2.ifc"] {
            assert_eq!(of(n), None, "{n}");
        }
        std::fs::write(d.join("house.edited.loads.json"), "{}").unwrap();
        assert_eq!(of("house.edited.ifc").as_deref(), Some("house.edited.loads.json"));
        assert!(path_of(d.join("house.ifc").to_str().unwrap(), "results").is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
