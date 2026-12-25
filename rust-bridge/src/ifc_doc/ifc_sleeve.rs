// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Sleeves: a piece of pipe set into a wall or a slab where a pipe of a sleeved system passes (`sleeve: true` of the
//! system in the palette). The sleeve is the smallest pipe of the chosen set (`sleeves` of the palette) whose inside
//! is at least `gap_min` larger than what passes through it; the opening in the host is the outside of the sleeve,
//! so the factory casts the sleeve in. A wall: the sleeve is as long as the wall is thick; a slab: it stands
//! `slab_above` over the finished floor, which is the top of what lies on the slab there, or the slab itself.
//!
//! In IFC a sleeve is an `IfcBuildingElementProxy` (`USERDEFINED`, `ObjectType` `SLEEVE`) in its opening by
//! `IfcRelFillsElement`, contained in the storey of the host, with a body of an `IfcCircleHollowProfileDef` extruded
//! through the host, its material by `IfcRelAssociatesMaterial` and the set `SKT_Sleeve` (`OuterDiameter`,
//! `WallThickness`, `InnerDiameter`, `Length`, `Material`, `Set`). It is derived from its opening
//! (`SKT_Auto.Source = sleeve`, `From` = the opening): it is made with the opening and goes with it.

use ifc::{authoring_handle, AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{body, extrude, first_of, named, placement, r, real, run_batch, Site};
use super::ifc_edit::{cascade_remove, guid, relations_of, Touched, IV, V3};
use super::ifc_mep::{attr, attr_ref, write_props};
use super::ifc_palette::{sleeve_material, sleeve_pipes, sleeve_rules};
use super::ifc_penetration::{dot, len3, prop_text, AUTO_SET};
use super::*;

pub(super) const SLEEVE_SET: &str = "SKT_Sleeve";
pub(super) const OBJECT_TYPE: &str = "SLEEVE";

/// A sleeve pipe: outside diameter and wall in metres, its set and material (ids of the palette).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sleeve {
    pub od: f64,
    pub wall: f64,
    pub set: String,
    pub material: String,
}

impl Sleeve {
    pub fn inner(&self) -> f64 {
        self.od - 2.0 * self.wall
    }
}

/// The least difference of the inside of a sleeve and what passes through it (metres).
pub(super) fn gap_min() -> f64 {
    sleeve_rules()["gap_min"].as_f64().unwrap_or(0.005)
}

/// How far a sleeve stands over the finished floor (metres).
fn slab_above() -> f64 {
    sleeve_rules()["slab_above"].as_f64().unwrap_or(0.03)
}

/// The screed, the insulation and the tiles of a floor are together no thicker than this (metres).
const FLOOR: f64 = 0.35;

/// How much lies on the slab `host` round the point `at` of its top: a floor covering, a screed as a slab of its own.
/// It is measured beside the hole, `beside` metres from its middle: the floor may have its own hole there already.
fn floor_on(m: &Model, schema: &Schema, host: EntityId, at: V3, beside: f64) -> f64 {
    let ids: Vec<EntityId> = ["IfcCovering", "IfcSlab"].iter().flat_map(|c| super::ifc_penetration::ids_of(m, schema, c)).filter(|i| *i != host).collect();
    let near = |b: &super::ifc_penetration::Body| (0..2).all(|k| b.lo[k] <= at[k] && b.hi[k] >= at[k]) && b.hi[2] > at[2] && b.lo[2] < at[2] + FLOOR;
    let mut layers: Vec<(f64, f64)> = Vec::new();
    for b in super::ifc_penetration::bodies(m, &ids, true).iter().filter(|b| near(b)) {
        // where the lines straight up beside the hole go in and out
        let from = [[beside, 0.0], [-beside, 0.0], [0.0, beside], [0.0, -beside]].map(|d| [at[0] + d[0], at[1] + d[1], at[2] - 1.0]);
        let hits: Vec<f64> = from.iter().flat_map(|o| b.tris.iter().filter_map(|t| super::ifc_penetration::ray_triangle(*o, [0.0, 0.0, 1.0], t))).map(|h| h - 1.0).collect();
        if let (Some(a), Some(z)) = (hits.iter().copied().min_by(f64::total_cmp), hits.iter().copied().max_by(f64::total_cmp)) {
            layers.push((a, z));
        }
    }
    layers.sort_by(|a, b| a.0.total_cmp(&b.0));
    // one on the other from the slab up; what hangs higher is no floor
    layers.into_iter().fold(0.0, |top, (a, z)| if a <= top + 0.005 && z > top && z <= FLOOR { z } else { top })
}

/// The sleeve for what passes in a circle of diameter `need`: the smallest of the chosen set with room for it.
pub(super) fn pick(need: f64) -> Option<Sleeve> {
    let (set, material, pipes) = sleeve_pipes(None)?;
    let want = need + gap_min() - 1e-9;
    pipes.into_iter().find(|(od, w)| od - 2.0 * w >= want).map(|(od, wall)| Sleeve { od, wall, set, material })
}

/// The smallest circle around circles (`centre`, diameter) seen along `n`: its centre (in the plane of the first
/// centre) and diameter. Two circles are exact; more are taken one at a time.
pub(super) fn enclose(discs: &[(V3, f64)], n: V3) -> Option<(V3, f64)> {
    let (&(c0, d0), rest) = discs.split_first()?;
    let flat = |c: V3| -> V3 {
        let k = dot([c[0] - c0[0], c[1] - c0[1], c[2] - c0[2]], n);
        [c[0] - n[0] * k, c[1] - n[1] * k, c[2] - n[2] * k]
    };
    let (mut c, mut rad) = (c0, d0 / 2.0);
    for &(ci, di) in rest {
        let ci = flat(ci);
        let ri = di / 2.0;
        let v = [ci[0] - c[0], ci[1] - c[1], ci[2] - c[2]];
        let d = len3(v);
        if d + ri <= rad {
            continue;
        }
        if d + rad <= ri {
            c = ci;
            rad = ri;
            continue;
        }
        let big = (d + rad + ri) / 2.0;
        let k = (big - rad) / d;
        c = [c[0] + v[0] * k, c[1] + v[1] * k, c[2] + v[2] * k];
        rad = big;
    }
    Some((c, 2.0 * rad))
}

/// Is this element a sleeve (of this program or of another that marks it the same way)?
pub(super) fn is_sleeve(m: &Model, schema: &Schema, id: EntityId) -> bool {
    m.get(id).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCBUILDINGELEMENTPROXY"))
        && attr(m, schema, id, "ObjectType").and_then(|v| v.unwrap_typed().as_text().map(|s| s.eq_ignore_ascii_case(OBJECT_TYPE))).unwrap_or(false)
}

/// The sleeves that fill an opening.
pub(super) fn of_opening(m: &Model, schema: &Schema, opening: EntityId) -> Vec<EntityId> {
    ifc::fillings_of(m, schema, opening).unwrap_or_default().into_iter().filter(|f| is_sleeve(m, schema, *f)).collect()
}

/// The opening a sleeve fills.
pub(super) fn opening_of(m: &Model, schema: &Schema, sleeve: EntityId) -> Option<EntityId> {
    relations_of(m, schema, sleeve, "IfcRelFillsElement", "RelatedBuildingElement")
        .unwrap_or_default()
        .into_iter()
        .find_map(|rel| attr_ref(m, schema, rel, "RelatingOpeningElement"))
}

/// Remove the sleeves of an opening (before the opening goes); their GlobalIds go to `gone`.
pub(super) fn remove_of(m: &mut Model, schema: &'static Schema, opening: EntityId, gone: &mut Vec<String>) -> Result<(), ApiErr> {
    for s in of_opening(m, schema, opening) {
        cascade_remove(m, schema, s, gone)?;
    }
    Ok(())
}

/// The sleeve of an opening as the table gives it: its GlobalId, outside, wall, length (metres), material, set.
pub(super) fn describe(m: &Model, schema: &Schema, opening: EntityId, lang: &str) -> Option<J> {
    let s = of_opening(m, schema, opening).into_iter().next()?;
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let real_of = |name: &str| super::ifc_mep::prop_real(m, schema, s, SLEEVE_SET, name).map(|x| x * k);
    let material = prop_text(m, schema, s, SLEEVE_SET, "Material").unwrap_or_default();
    let set = prop_text(m, schema, s, SLEEVE_SET, "Set");
    let shown = set.as_deref().and_then(|_| {
        sleeve_rules()["materials"].as_object().and_then(|all| {
            all.iter().find(|(_, v)| v["ifc"].as_str() == Some(material.as_str())).map(|(id, _)| sleeve_material(id, lang).1)
        })
    });
    Some(json!({
        "guid": guid(m, schema, s),
        "od": real_of("OuterDiameter"),
        "wall": real_of("WallThickness"),
        "inner": real_of("InnerDiameter"),
        "length": real_of("Length"),
        "material": material,
        "material_name": shown.unwrap_or_else(|| material.clone()),
        "set_name": set.as_deref().map(|id| super::ifc_palette::sleeve_set_name(id, lang)),
        "set": set,
    }))
}

/// Make the sleeve `sl` in `opening` of `host` (frame `s`): it starts on the face `lo` of the host along `n` (the
/// normal the opening was cut along) and runs `thick` through it, at `centre` across. Returns its GlobalId.
#[allow(clippy::too_many_arguments)]
pub(super) fn make(
    m: &mut Model,
    schema: &'static Schema,
    s: &Site,
    host: EntityId,
    opening: EntityId,
    centre: V3,
    u: V3,
    n: V3,
    thick: f64,
    sl: &Sleeve,
    t: &mut Touched,
) -> Result<String, ApiErr> {
    // through a slab the sleeve stands over the finished floor
    let above = if n[2].abs() > 0.8 {
        let top = if n[2] < 0.0 { centre } else { [0, 1, 2].map(|k| centre[k] + n[k] * thick) };
        floor_on(m, schema, host, top, sl.od / 2.0 + 0.05) + slab_above()
    } else {
        0.0
    };
    let (start, length) = if above > 0.0 && n[2] < 0.0 { (-above, thick + above) } else { (0.0, thick + above) };
    let at = [centre[0] + n[0] * start, centre[1] + n[1] * start, centre[2] + n[2] * start];
    let (ifc_material, _) = sleeve_material(&sl.material, "en");
    let mm = |x: f64| x * 1000.0;
    let name = format!("Sleeve {} {}x{} L={}", ifc_material, trim(mm(sl.od)), trim(mm(sl.wall)), mm(length).round());
    let mut ops = Vec::new();
    let pl = placement(&mut ops, s, at, u, n, s.placement)?;
    let mut attrs = named(&[("Name", IV::Text(name.into())), ("ObjectType", IV::Text(OBJECT_TYPE.into()))]);
    if ifc::attribute_slot(schema, "IfcBuildingElementProxy", "PredefinedType").is_ok() {
        attrs.push(("PredefinedType".into(), IV::Enum("USERDEFINED".into())));
    }
    let storey = super::ifc_penetration::container_of(m, schema, host);
    ops.push(AuthorOp::Product {
        type_name: "IfcBuildingElementProxy".into(),
        container: storey,
        attributes: attrs,
        placement: Some(authoring_handle(pl)),
        type_object: None,
        owner_history: s.owner,
    });
    let prod = ops.len() - 1;
    ops.push(AuthorOp::Create { type_name: "IfcCartesianPoint".into(), attributes: named(&[("Coordinates", super::ifc_author::reals(&[0.0, 0.0]))]) });
    let c = ops.len() - 1;
    ops.push(AuthorOp::Create { type_name: "IfcAxis2Placement2D".into(), attributes: named(&[("Location", r(c))]) });
    let pos = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcCircleHollowProfileDef".into(),
        attributes: named(&[
            ("ProfileType", IV::Enum("AREA".into())),
            ("Position", r(pos)),
            ("Radius", real(s.len(sl.od / 2.0))),
            ("WallThickness", real(s.len(sl.wall))),
        ]),
    });
    let prof = ops.len() - 1;
    let solid = extrude(&mut ops, prof, s.len(length));
    body(&mut ops, s, solid, prod);
    let mut fills = named(&[("RelatingOpeningElement", IV::Ref(opening)), ("RelatedBuildingElement", r(prod))]);
    if let Some(o) = s.owner {
        fills.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    ops.push(AuthorOp::Create { type_name: "IfcRelFillsElement".into(), attributes: fills });
    let mat = m
        .ids_of_type("IFCMATERIAL")
        .iter()
        .copied()
        .find(|id| attr(m, schema, *id, "Name").and_then(|v| v.as_text().map(|x| x == ifc_material)).unwrap_or(false));
    let mat = match mat {
        Some(id) => IV::Ref(id),
        None => {
            ops.push(AuthorOp::Create { type_name: "IfcMaterial".into(), attributes: named(&[("Name", IV::Text(ifc_material.as_str().into()))]) });
            r(ops.len() - 1)
        }
    };
    let mut rel = named(&[("RelatedObjects", IV::List(vec![r(prod)])), ("RelatingMaterial", mat)]);
    if let Some(o) = s.owner.or_else(|| schema.name().to_ascii_uppercase().starts_with("IFC2X3").then(|| first_of(m, "IFCOWNERHISTORY")).flatten()) {
        rel.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    ops.push(AuthorOp::Create { type_name: "IfcRelAssociatesMaterial".into(), attributes: rel });
    let out = run_batch(m, schema, &ops, prod)?;
    let id = out.product;
    let g = guid(m, schema, id).unwrap_or_default();
    let k = s.to_m;
    let one = |set: &str, name: &str, v: J, ty: &'static str| (id, set.to_string(), name.to_string(), v, Some(ty));
    let props = vec![
        one(AUTO_SET, "Source", json!("sleeve"), "IFCLABEL"),
        one(AUTO_SET, "From", json!(guid(m, schema, opening).unwrap_or_default()), "IFCTEXT"),
        one(SLEEVE_SET, "OuterDiameter", json!(sl.od / k), "IFCPOSITIVELENGTHMEASURE"),
        one(SLEEVE_SET, "WallThickness", json!(sl.wall / k), "IFCPOSITIVELENGTHMEASURE"),
        one(SLEEVE_SET, "InnerDiameter", json!(sl.inner() / k), "IFCPOSITIVELENGTHMEASURE"),
        one(SLEEVE_SET, "Length", json!(length / k), "IFCPOSITIVELENGTHMEASURE"),
        one(SLEEVE_SET, "Material", json!(ifc_material), "IFCLABEL"),
        one(SLEEVE_SET, "Set", json!(sl.set), "IFCLABEL"),
    ];
    write_props(m, schema, props, t)?;
    t.created.push(g.clone());
    Ok(g)
}

/// A number of millimetres as it is written: whole without a point, else one decimal.
pub(super) fn trim(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_sleeve_with_room_is_taken() {
        // a pipe of 50 mm: 50 + 5 = 55 inside: 60 x 2.9 has 54.2, so 76 x 3.5 (69)
        let s = pick(0.050).expect("a sleeve");
        assert!((s.od - 0.076).abs() < 1e-9 && (s.wall - 0.0035).abs() < 1e-9, "{s:?}");
        // a pipe of 20 mm: 26 x 2.0 has 22 inside, not 25: 34 x 2.0 (30)
        let s = pick(0.020).expect("a sleeve");
        assert!((s.od - 0.034).abs() < 1e-9, "{s:?}");
        assert!(pick(5.0).is_none());
    }

    #[test]
    fn two_circles_are_enclosed_exactly() {
        let (c, d) = enclose(&[([0.0, 0.0, 0.0], 0.02), ([0.05, 0.0, 0.3], 0.01)], [0.0, 0.0, 1.0]).unwrap();
        // from -0.01 to 0.055 along x
        assert!((d - 0.065).abs() < 1e-9, "{d}");
        assert!((c[0] - 0.0225).abs() < 1e-9 && c[2].abs() < 1e-9, "{c:?}");
    }
}
