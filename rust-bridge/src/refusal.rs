// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C18.1: a refusal that says why, which parameter is at fault and what would work.
//!
//! An error stays `{ok: false, error: {code, msg}}` with the codes and HTTP statuses of before. A refusal made here
//! adds `reason` (the exact cause, a word of `docs/API.md`), `param` (the parameter of the request at fault), `fix`
//! (at most three ready requests that work) and `details` (the numbers behind the refusal).
//!
//! The error of the core travels as `(code, msg)` (`ApiErr`) through every layer, a batch prefixes it with the number
//! of the failing edit, and so on. So the extra fields ride at the end of `msg`, after one record separator (U+001E),
//! as JSON; [`error_json`] takes them apart when the reply is written, so no caller ever sees the separator.
use serde_json::{json, Map, Value};

use crate::ifc_doc::ApiErr;

/// Between the text of a message and the JSON of its extra fields.
pub const SEP: char = '\u{1e}';
/// Ready requests a refusal offers at most.
pub const MAX_FIX: usize = 3;

/// A refusal under construction: `Refusal::new(code, reason, msg).param(..).fix(..).into()`.
pub struct Refusal {
    code: String,
    reason: String,
    msg: String,
    param: Option<String>,
    fix: Vec<Value>,
    details: Option<Value>,
}

impl Refusal {
    pub fn new(code: &str, reason: &str, msg: impl Into<String>) -> Self {
        Refusal { code: code.into(), reason: reason.into(), msg: msg.into(), param: None, fix: Vec::new(), details: None }
    }

    /// `bad_args` with a reason.
    pub fn bad(reason: &str, msg: impl Into<String>) -> Self {
        Self::new("bad_args", reason, msg)
    }

    /// The parameter of the request at fault (`at`, `target`, `params.width` ...).
    pub fn param(mut self, p: &str) -> Self {
        self.param = Some(p.into());
        self
    }

    /// A request that works instead; past [`MAX_FIX`] the rest are dropped.
    pub fn fix(mut self, request: Value) -> Self {
        if self.fix.len() < MAX_FIX && !request.is_null() {
            self.fix.push(request);
        }
        self
    }

    /// The numbers behind the refusal.
    pub fn details(mut self, d: Value) -> Self {
        self.details = Some(d);
        self
    }

    pub fn err(self) -> ApiErr {
        self.into()
    }
}

impl From<Refusal> for ApiErr {
    fn from(r: Refusal) -> ApiErr {
        let mut extra = Map::new();
        extra.insert("reason".into(), json!(r.reason));
        if let Some(p) = r.param {
            extra.insert("param".into(), json!(p));
        }
        if !r.fix.is_empty() {
            extra.insert("fix".into(), Value::Array(r.fix));
        }
        if let Some(d) = r.details {
            extra.insert("details".into(), d);
        }
        // the text itself never holds the separator: it would cut the message short
        let text = r.msg.replace(SEP, " ");
        (r.code, format!("{text}{SEP}{}", Value::Object(extra)))
    }
}

/// The text of a message without the extra fields (what a person reads).
pub fn text(msg: &str) -> &str {
    msg.split(SEP).next().unwrap_or(msg)
}

/// The reason of a refusal, when it has one.
pub fn reason(msg: &str) -> Option<String> {
    let (_, tail) = msg.split_once(SEP)?;
    serde_json::from_str::<Value>(tail).ok()?.get("reason")?.as_str().map(str::to_string)
}

/// The `error` object of a reply: `{code, msg}`, plus `reason`, `param`, `fix` and `details` of a refusal.
pub fn error_json(code: &str, msg: &str) -> Value {
    let mut e = json!({"code": code, "msg": text(msg)});
    if let Some((_, tail)) = msg.split_once(SEP) {
        if let Ok(Value::Object(extra)) = serde_json::from_str::<Value>(tail) {
            for (k, v) in extra {
                e[k.as_str()] = v;
            }
        }
    }
    e
}

/// Metres as the messages write them: three decimals, no trailing zeros beyond two (`0.90`, `1.25`, `0.005`).
pub fn m(x: f64) -> String {
    let s = format!("{:.3}", x);
    match s.strip_suffix('0') {
        Some(t) if !t.ends_with('.') => t.to_string(),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extra_fields_ride_behind_the_text_and_come_apart_in_the_reply() {
        let e: ApiErr = Refusal::bad("opening_out_of_wall", "it does not fit")
            .param("at")
            .fix(json!({"op": "edit"}))
            .fix(json!({"op": "edit", "n": 2}))
            .fix(json!({"op": "edit", "n": 3}))
            .fix(json!({"op": "edit", "n": 4}))
            .details(json!({"wall": 5.0}))
            .into();
        assert_eq!(e.0, "bad_args");
        assert_eq!(text(&e.1), "it does not fit");
        assert_eq!(reason(&e.1).as_deref(), Some("opening_out_of_wall"));
        let j = error_json(&e.0, &e.1);
        assert_eq!(j["msg"], "it does not fit");
        assert_eq!(j["param"], "at");
        assert_eq!(j["fix"].as_array().unwrap().len(), MAX_FIX);
        assert_eq!(j["details"]["wall"], 5.0);
        // a batch puts the number of the edit and the code in front: the tail still comes apart
        let batch = format!("not_found: {}", e.1);
        assert_eq!(error_json("edit_failed", &batch)["msg"], "not_found: it does not fit");
        // a plain error is unchanged
        assert_eq!(error_json("io", "disk full"), json!({"code": "io", "msg": "disk full"}));
    }

    #[test]
    fn metres_read_well() {
        assert_eq!(m(0.9), "0.90");
        assert_eq!(m(1.25), "1.25");
        assert_eq!(m(0.005), "0.005");
        assert_eq!(m(5.0), "5.00");
        assert_eq!(m(-0.45), "-0.45");
    }
}
