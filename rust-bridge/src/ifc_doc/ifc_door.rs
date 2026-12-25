// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C15.2: how a door opens, both ways. One table ties the kind of door the screen and an agent name
//! (`single_swing_left`, `double_door_sliding` ...) to `IfcDoorTypeOperationEnum`; `add_door {kind}` writes it into
//! `IfcDoor.OperationType` (`USERDEFINED` with `kind_name` into `UserDefinedOperationType`), and `get` reads the kind
//! back. Which values a release allows is said by the library's schema. IFC2X3 keeps the operation in the door's
//! style, which SikkatuCAD does not write: a kind for an IFC2X3 model is refused with the reason.
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::IV;
use super::ifc_mep::{attr, attr_enum, enum_values};
use super::*;
use crate::refusal::Refusal;

/// A kind of door: its name, the enum value, the way it opens and to which side (`left`, `right`, `both`, `none`).
pub(super) struct DoorKind {
    pub kind: &'static str,
    pub operation: &'static str,
    pub moves: &'static str,
    pub side: &'static str,
    pub leaves: u8,
}

const fn k(kind: &'static str, operation: &'static str, moves: &'static str, side: &'static str, leaves: u8) -> DoorKind {
    DoorKind { kind, operation, moves, side, leaves }
}

/// The one table (spec 15.2).
pub(super) const DOOR_KINDS: &[DoorKind] = &[
    k("single_swing_left", "SINGLE_SWING_LEFT", "swing", "left", 1),
    k("single_swing_right", "SINGLE_SWING_RIGHT", "swing", "right", 1),
    k("double_door_single_swing", "DOUBLE_DOOR_SINGLE_SWING", "swing", "both", 2),
    k("double_swing_left", "DOUBLE_SWING_LEFT", "pendulum", "left", 1),
    k("double_swing_right", "DOUBLE_SWING_RIGHT", "pendulum", "right", 1),
    k("sliding_to_left", "SLIDING_TO_LEFT", "sliding", "left", 1),
    k("sliding_to_right", "SLIDING_TO_RIGHT", "sliding", "right", 1),
    k("double_door_sliding", "DOUBLE_DOOR_SLIDING", "sliding", "both", 2),
    k("folding_to_left", "FOLDING_TO_LEFT", "folding", "left", 1),
    k("folding_to_right", "FOLDING_TO_RIGHT", "folding", "right", 1),
    k("double_door_folding", "DOUBLE_DOOR_FOLDING", "folding", "both", 2),
    k("rollingup", "ROLLINGUP", "rolling", "none", 1),
    k("revolving", "REVOLVING", "revolving", "none", 1),
    k("userdefined", "USERDEFINED", "other", "none", 1),
];

fn by_name(name: &str) -> Option<&'static DoorKind> {
    DOOR_KINDS.iter().find(|d| d.kind.eq_ignore_ascii_case(name) || d.operation.eq_ignore_ascii_case(name))
}

/// How a door of this `OperationType` moves and where it hangs.
pub(super) fn moves_of(operation: &str) -> Option<(&'static str, &'static str)> {
    by_name(operation).map(|d| (d.moves, d.side))
}

/// The table for `palette` (what the screen and an agent can choose from).
pub(super) fn kinds_json() -> J {
    J::Array(
        DOOR_KINDS
            .iter()
            .map(|d| json!({"kind": d.kind, "operation": d.operation, "moves": d.moves, "side": d.side, "leaves": d.leaves}))
            .collect(),
    )
}

/// The attributes of a new door for `params.kind` (and `kind_name` for a user-defined one); none without a kind.
pub(super) fn operation_attrs(schema: &Schema, p: &J) -> Result<Vec<(String, IV)>, ApiErr> {
    let Some(name) = p.get("kind").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let kind = by_name(name).ok_or_else(|| {
        ApiErr::from(
            Refusal::bad("door_kind_unknown", format!("\"kind\" {name} is not a kind of door"))
                .param("kind")
                .details(json!({"kinds": DOOR_KINDS.iter().map(|d| d.kind).collect::<Vec<_>>()})),
        )
    })?;
    let allowed = enum_values(schema, "IfcDoor", "OperationType");
    if allowed.is_empty() {
        return Err(Refusal::new(
            "not_supported_for_format",
            "door_kind_ifc2x3",
            "this model is IFC2X3: the way a door opens lives in its style (IfcDoorStyle), which SikkatuCAD does not write; add the door without \"kind\"",
        )
        .param("kind")
        .into());
    }
    if !allowed.iter().any(|a| a.eq_ignore_ascii_case(kind.operation)) {
        return Err(Refusal::bad("door_kind_unknown", format!("{} is not allowed by {}", kind.operation, schema.name())).param("kind").into());
    }
    let mut out = vec![("OperationType".to_string(), IV::Enum(kind.operation.into()))];
    if kind.operation == "USERDEFINED" {
        let label = p.get("kind_name").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).ok_or_else(|| {
            ApiErr::from(Refusal::bad("param_missing", "a user-defined door needs \"kind_name\" (what it is)").param("kind_name"))
        })?;
        out.push(("UserDefinedOperationType".to_string(), IV::Text(label.into())));
    }
    Ok(out)
}

/// How a door opens, read back: `{kind, operation, moves, side, leaves, kind_name?}`; null for no door or no value.
pub(super) fn kind_of(m: &Model, schema: &Schema, door: EntityId) -> J {
    let Some(op) = attr_enum(m, schema, door, "OperationType") else {
        return J::Null;
    };
    let Some(d) = by_name(&op) else {
        return json!({"kind": null, "operation": op});
    };
    let mut out = json!({"kind": d.kind, "operation": d.operation, "moves": d.moves, "side": d.side, "leaves": d.leaves});
    if d.operation == "USERDEFINED" {
        if let Some(t) = attr(m, schema, door, "UserDefinedOperationType").and_then(|v| v.unwrap_typed().as_text()) {
            out["kind_name"] = json!(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_reads_back_by_its_name_and_by_its_value() {
        for d in DOOR_KINDS {
            assert_eq!(by_name(d.kind).map(|x| x.operation), Some(d.operation));
            assert_eq!(by_name(d.operation).map(|x| x.kind), Some(d.kind));
        }
        let mut seen = std::collections::HashSet::new();
        assert!(DOOR_KINDS.iter().all(|d| seen.insert(d.operation)), "one row per value");
    }
}
