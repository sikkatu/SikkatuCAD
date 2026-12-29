// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What a building code asks of reinforcement. The numbers are those that SIKKATU designs by (`assets/norms`), so both
//! programs mean the same when they speak of a code. A model does not say which country it is for: without an answer only
//! the geometry is judged.
use std::sync::OnceLock;

use serde_json::{json, Value as J};

use crate::refusal::Refusal;
use super::ApiErr;

const DETAILS: &str = include_str!("../../assets/norms/sp-ru/details.json");
const MATERIALS: &str = include_str!("../../assets/norms/sp-ru/materials.json");

/// The codes that are known: the word of a request, the names of the documents.
const DOCS: &[(&str, &str)] = &[("sp63", "СП 63.13330.2018"), ("sp430", "СП 430.1325800.2018")];

pub(super) struct Norm {
    details: J,
    materials: J,
}

impl Norm {
    /// The code that a request asks for: `sp63`, or `none` for the geometry alone.
    pub fn asked(v: &J) -> Result<Option<&'static Norm>, ApiErr> {
        static SP: OnceLock<Option<Norm>> = OnceLock::new();
        match v.get("norm").and_then(J::as_str).unwrap_or("none") {
            "none" | "" => Ok(None),
            "sp63" => Ok(SP.get_or_init(|| Some(Norm { details: serde_json::from_str(DETAILS).ok()?, materials: serde_json::from_str(MATERIALS).ok()? })).as_ref()),
            other => Err(Refusal::bad("param_bad_value", format!("\"norm\": {other:?} is neither \"sp63\" nor \"none\"")).param("norm").details(json!({"norms": ["sp63", "none"]})).into()),
        }
    }

    /// A number of a rule, in the units of the code: millimetres, diameters, per cent or shares.
    pub fn n(&self, rule: &str, name: &str) -> f64 {
        self.details[rule][name].as_f64().unwrap_or(0.0)
    }

    /// Where a rule stands: the document and its clause.
    pub fn clause(&self, rule: &str) -> J {
        let s = &self.details[rule]["source"];
        let doc = s["doc"].as_str().unwrap_or_default();
        json!({"doc": DOCS.iter().find(|d| d.0 == doc).map_or(doc, |d| d.1), "clause": s["clause"]})
    }

    fn row(&self, of: &str, named: &str, name: &str) -> Option<f64> {
        self.materials[of]["rows"].as_array()?.iter().find(|r| r["class"].as_str() == Some(named))?[name].as_f64()
    }

    /// The tensile strength of a concrete, MPa, by the class in its name: `B25`, `Concrete В25 W6`.
    pub fn rbt(&self, concrete: &str) -> Option<f64> {
        let text = concrete.to_uppercase().replace('В', "B").replace(',', ".");
        text.split(|c: char| !(c.is_alphanumeric() || c == '.')).find_map(|w| self.row("concrete", w, "rbt_mpa"))
    }

    /// The same for the concrete of an element. The class stands beside the name where the name is that of another code: `fc' 240 ksc`,
    /// `B25`.
    pub fn rbt_of(&self, r: &super::ifc_takeoff::Reader, id: ifc::EntityId) -> Option<f64> {
        r.material(id).and_then(|c| self.rbt(&c)).or_else(|| self.rbt(super::ifc_concrete::told(r, id)["class"].as_str()?))
    }

    /// The design strength of a steel, MPa, by its class: `A500C` is `A500`.
    pub fn rs(&self, steel: &str) -> Option<f64> {
        let text = steel.to_uppercase().replace('А', "A").replace('В', "B");
        let mut rows: Vec<&str> = self.materials["rebar"]["rows"].as_array()?.iter().filter_map(|r| r["class"].as_str()).collect();
        rows.sort_by_key(|c| std::cmp::Reverse(c.len()));
        rows.into_iter().find(|c| text.split(|x: char| !x.is_alphanumeric()).any(|w| w.starts_with(c))).and_then(|c| self.row("rebar", c, "rs_mpa"))
    }

    /// The length in which a bar gives all of its strength to the concrete, mm (SP 63, 10.3.24, 10.3.25).
    pub fn anchor(&self, d_mm: f64, rs: f64, rbt: f64) -> f64 {
        let thick = if d_mm > self.n("bond", "thick_over_mm") { self.n("bond", "thick") } else { 1.0 };
        rs * d_mm / (4.0 * self.n("bond", "ribbed") * thick * rbt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_the_codes_are_those_of_sikkatu() {
        let sum = |text: &str| crate::sha256::hex_of(text.as_bytes());
        assert_eq!(sum(DETAILS), "191175871218f4961123e1e031507ba2de3e24cd803eac3fb1a53cd6fd2cba95");
        assert_eq!(sum(MATERIALS), "15380efca1e35948e97fc249c2fa3feff48449bfe5d46a0c47c43abec6a18c25");
    }

    #[test]
    fn a_code_knows_its_steel_and_concrete_whatever_the_letters() {
        let n = Norm::asked(&json!({"norm": "sp63"})).unwrap().unwrap();
        assert_eq!([n.rbt("Concrete В25 W6"), n.rbt("B25"), n.rbt("C25/30"), n.rs("Steel А500С"), n.rs("A240"), n.rs("S235")], [Some(1.05), Some(1.05), None, Some(435.0), Some(210.0), None]);
        // 16 mm of A500 in B25: 435 * 16 / (4 * 2.5 * 1.05)
        assert_eq!(n.anchor(16.0, 435.0, 1.05).round(), 663.0);
        assert_eq!(n.clause("gap"), json!({"doc": "СП 63.13330.2018", "clause": "10.3.5"}));
        assert!(Norm::asked(&json!({})).unwrap().is_none());
        assert!(Norm::asked(&json!({"norm": "aci"})).is_err());
    }
}
