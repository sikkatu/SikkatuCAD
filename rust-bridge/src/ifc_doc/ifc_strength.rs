// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Nobody has reckoned an element that was given another size, place, opening, concrete or steel here. The journal of the
//! edits knows that, but it stays with the session and its passport, so the element carries it itself: `SKT_Strength.Checked`
//! is no. It goes with the file wherever that is saved. This program never writes yes; whoever has checked the element does.

use std::collections::HashSet;

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{guid, Touched};
use super::ifc_mep::write_props;
use super::ifc_penetration::{attr_bool_prop, ids_of};
use super::{ApiErr, IfcDoc};

pub(super) const STRENGTH_SET: &str = "SKT_Strength";
const CHECKED: &str = "Checked";

/// The classes whose strength somebody has to reckon.
pub(super) const CARRY: &[&str] = &["IfcSlab", "IfcColumn", "IfcBeam", "IfcFooting", "IfcPile", "IfcWall", "IfcMember", "IfcStair", "IfcStairFlight"];

/// The edits after which an element is another one than was reckoned.
pub(crate) const UNRECKONED: &[&str] = &[
    "resize", "set_concrete", "add_opening", "move", "move_normal", "rotate", "add_slab", "add_column", "add_beam", "add_element", "add_preset", "clone", "duplicate_storey", "slide", "resize_opening",
    "lay_rebar", "freeze_rebar",
];

fn said(m: &Model, schema: &Schema, id: EntityId) -> Option<bool> {
    attr_bool_prop(m, schema, id, STRENGTH_SET, CHECKED)
}

fn carrying(m: &Model, schema: &Schema) -> Vec<EntityId> {
    CARRY.iter().flat_map(|c| ids_of(m, schema, c)).collect()
}

/// The element whose bar `action` takes out or puts elsewhere: with other bars in it, it is another one too.
pub(super) fn bar_of(m: &Model, schema: &'static Schema, action: &str, target: Option<&str>) -> Option<String> {
    if !matches!(action, "delete" | "move" | "move_normal" | "rotate" | "slide" | "clone") {
        return None;
    }
    let bar = super::ifc_edit::find_guid(m, target?).ok().filter(|id| super::ifc_edit::is_a(m, schema, *id, "IfcReinforcingElement"))?;
    guid(m, schema, super::ifc_takeoff::Reader::new(m, schema, false).ok()?.host(bar)?)
}

/// After `action`: the element that it was for, those that it changed with it and those that it made are not checked, nor is the
/// one whose bar it was (`held`).
pub(super) fn follow(m: &mut Model, schema: &'static Schema, action: &str, target: Option<&str>, held: Option<&str>, t: &Touched) -> Result<(), ApiErr> {
    if held.is_none() && !UNRECKONED.contains(&action) {
        return Ok(());
    }
    let also = t.info.get("elements").and_then(J::as_array).into_iter().flatten().filter_map(J::as_str);
    let of: HashSet<&str> = target.into_iter().chain(held).chain(also).chain(t.created.iter().map(String::as_str)).collect();
    let mark: Vec<_> = carrying(m, schema)
        .into_iter()
        .filter(|id| guid(m, schema, *id).is_some_and(|g| of.contains(g.as_str())) && said(m, schema, *id) != Some(false))
        .map(|id| (id, STRENGTH_SET.to_string(), CHECKED.to_string(), json!(false), Some("IFCBOOLEAN")))
        .collect();
    if mark.is_empty() {
        return Ok(());
    }
    // what is told of the edit stays what the person has asked for
    write_props(m, schema, mark, &mut Touched::default())
}

impl IfcDoc {
    /// The elements that were changed since the strength was reckoned: those that say so, and those that only the `journal`
    /// knows. One that was checked since says that itself.
    pub(crate) fn unreckoned(&self, journal: &HashSet<String>) -> HashSet<String> {
        let (m, schema) = (&self.model, self.schema);
        let known = carrying(m, schema).into_iter().filter_map(|id| Some((guid(m, schema, id)?, said(m, schema, id))));
        known.filter(|(g, says)| says.map_or(journal.contains(g), |yes| !yes)).map(|(g, _)| g).collect()
    }
}
