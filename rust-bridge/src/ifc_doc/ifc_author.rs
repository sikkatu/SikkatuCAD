// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 6A (supreme spec 9A.5), the IFC half of drawing and building: new elements and copies, made with the
//! library's checked authoring batches (`ifc::apply_authoring`). A batch is all or nothing and every record is
//! checked against the release the file declares (IFC2X3, IFC4, IFC4X3), so the result is a valid model, not a
//! guess at one.
//!
//! Actions (lengths in metres, world coordinates, like `move`; angles in degrees):
//!  - `add_storey`  `{name, elevation, building?}`
//!  - `add_wall`    `{start:[x,y], end:[x,y], thickness, height, z?, name?, storey?}`
//!  - `add_slab`    `{points:[[x,y],...], thickness, z?, name?, storey?}`
//!  - `add_column`  `{at:[x,y], width, depth, height, z?, round?, name?, storey?}` (`round`: a circle of diameter `width`)
//!  - `add_beam`    `{start:[x,y,z], end:[x,y,z], width, depth, name?, storey?}`
//!  - `add_opening` `{wall, at, width, height, sill?}`  (a void in an existing wall; `at` = distance along the wall)
//!  - `add_door`, `add_window` the same, with the door or window that fills the opening
//!  - `clone`       `{dx, dy, dz?, count?}` copies of an element with its openings and what fills them
//!
//! `storey` is the GlobalId of the spatial element that gets the new element (default: the first storey, else the
//! first building). A new element is a plain extrusion (swept solid), which every IFC viewer shows.
use ifc::geometry::Transform;
use ifc::{authoring_handle, AuthorOp, CopyProductOptions, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{
    apply_pt, bad, find_guid, guid, invert, is_a, leave_list, lin, num, place, relations_of, slot_of, text, Touched, IV, V3,
};
use super::*;
use crate::refusal::Refusal;

/// What an element needs to be made: where it goes, in which frame, and in which representation context.
pub(super) struct Site {
    pub(super) container: EntityId,
    pub(super) placement: Option<EntityId>,
    /// World -> the container's frame, in metres.
    pub(super) inv: Transform,
    /// Metres in one model length unit.
    pub(super) to_m: f64,
    pub(super) context: EntityId,
    pub(super) owner: Option<EntityId>,
    pub(super) container_z: f64,
}

pub(crate) fn is_author_action(a: &str) -> bool {
    matches!(
        a,
        "add_storey"
            | "add_wall"
            | "add_boundary"
            | "add_spaces"
            | "add_slab"
            | "add_covering"
            | "add_column"
            | "add_beam"
            | "add_opening"
            | "add_door"
            | "add_window"
            | "clone"
    )
}

/// The authoring actions that name no element (`clone` and the openings name one).
pub(crate) fn needs_no_target(a: &str) -> bool {
    matches!(a, "add_storey" | "add_wall" | "add_slab" | "add_covering" | "add_column" | "add_beam" | "add_boundary" | "add_spaces" | "take_over_walls" | "write_pours")
}

pub(super) fn pos_num(p: &J, key: &str) -> Result<f64, ApiErr> {
    match num(p, key)? {
        Some(x) if x > 0.0 => Ok(x),
        Some(_) => Err(Refusal::bad("param_not_positive", format!("\"{key}\" must be greater than zero")).param(key).into()),
        None => Err(Refusal::bad("param_missing", format!("params need \"{key}\" (metres)")).param(key).into()),
    }
}

pub(super) fn xy(v: &J, what: &str) -> Result<[f64; 2], ApiErr> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 2 || a.len() == 3)
        .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
        .filter(|a| a.iter().all(|x| x.is_finite()));
    a.ok_or_else(|| bad(format!("{what} is [x, y] in metres")))
}

pub(super) fn xyz(v: &J, what: &str) -> Result<[f64; 3], ApiErr> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?]))
        .filter(|a| a.iter().all(|x| x.is_finite()));
    a.ok_or_else(|| bad(format!("{what} is [x, y, z] in metres")))
}

pub(super) fn real(x: f64) -> IV {
    IV::Real(if x.abs() < 1e-12 { 0.0 } else { x })
}

pub(super) fn reals(v: &[f64]) -> IV {
    IV::List(v.iter().map(|x| real(*x)).collect())
}

pub(super) fn r(i: usize) -> IV {
    IV::Ref(authoring_handle(i))
}

pub(super) fn unit3(a: V3) -> Option<V3> {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    (n > 1e-12).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

fn spatial_ok(m: &Model, schema: &Schema, id: EntityId) -> bool {
    is_a(m, schema, id, "IfcSpatialElement") || is_a(m, schema, id, "IfcSpatialStructureElement")
}

pub(super) fn first_of(m: &Model, ty: &str) -> Option<EntityId> {
    m.ids_of_type(ty).first().copied()
}

/// The "Body" sub-context of the model, else its main model context (IFC2X3 has no sub-contexts).
pub(super) fn body_context(m: &Model) -> Option<EntityId> {
    let text_at = |id: EntityId, i: usize| -> String {
        m.get(id)
            .and_then(|e| e.attributes.get(i))
            .and_then(|v| v.as_text())
            .unwrap_or("")
            .to_ascii_uppercase()
    };
    m.ids_of_type("IFCGEOMETRICREPRESENTATIONSUBCONTEXT")
        .iter()
        .copied()
        .find(|id| text_at(*id, 0) == "BODY" && text_at(*id, 1) == "MODEL")
        .or_else(|| {
            m.ids_of_type("IFCGEOMETRICREPRESENTATIONCONTEXT")
                .iter()
                .copied()
                .find(|id| text_at(*id, 1) == "MODEL")
        })
}

pub(super) fn site(m: &Model, schema: &'static Schema, p: &J, key: &str, prefer_building: bool) -> Result<Site, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let container = match p.get(key).and_then(|x| x.as_str()) {
        Some(g) => {
            let id = find_guid(m, g)?;
            if !spatial_ok(m, schema, id) {
                return Err(bad(format!(
                    "\"{key}\" must be a storey, a building or another spatial element"
                )));
            }
            id
        }
        None => {
            let (a, b) = if prefer_building {
                ("IFCBUILDING", "IFCBUILDINGSTOREY")
            } else {
                ("IFCBUILDINGSTOREY", "IFCBUILDING")
            };
            first_of(m, a).or_else(|| first_of(m, b)).ok_or_else(|| {
                err(
                    "not_supported_for_format",
                    "the model has no storey or building to put the element in",
                )
            })?
        }
    };
    let world = ifc::product_world_transform(m, &units, container)
        .map_err(|e| err("model_broken", format!("placement of the container: {e}")))?;
    let placement = {
        let ty = m.get(container).map(|e| e.type_name.to_string()).unwrap_or_default();
        let slot = ifc::attribute_slot(schema, &ty, "ObjectPlacement")
            .map_err(|e| bad(e.to_string()))?
            .index;
        m.get(container)
            .and_then(|e| e.attributes.get(slot))
            .and_then(|v| v.as_ref_id())
    };
    let context = body_context(m).ok_or_else(|| {
        err(
            "not_supported_for_format",
            "the model has no geometric representation context",
        )
    })?;
    let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        Some(first_of(m, "IFCOWNERHISTORY").ok_or_else(|| {
            err(
                "not_supported_for_format",
                "an IFC2X3 model without an IfcOwnerHistory cannot take new elements",
            )
        })?)
    } else {
        None
    };
    Ok(Site {
        container,
        placement,
        inv: invert(&world),
        to_m: units.length_to_metres,
        context,
        owner,
        container_z: world.origin[2],
    })
}

impl Site {
    /// A world point (metres) in the container's frame, in model units.
    pub(super) fn pt(&self, w: V3) -> V3 {
        let l = apply_pt(&self.inv, w);
        [l[0] / self.to_m, l[1] / self.to_m, l[2] / self.to_m]
    }

    pub(super) fn dir(&self, w: V3) -> V3 {
        lin(&self.inv, w)
    }

    pub(super) fn len(&self, metres: f64) -> f64 {
        metres / self.to_m
    }
}

pub(super) fn named(attrs: &[(&str, IV)]) -> Vec<(String, IV)> {
    attrs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// `IfcCartesianPoint` + `IfcAxis2Placement3D` at the origin: the position of an extrusion in its element's frame.
pub(super) fn origin_axes(ops: &mut Vec<AuthorOp>) -> usize {
    ops.push(AuthorOp::Create {
        type_name: "IfcCartesianPoint".into(),
        attributes: named(&[("Coordinates", reals(&[0.0, 0.0, 0.0]))]),
    });
    let pt = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcAxis2Placement3D".into(),
        attributes: named(&[("Location", r(pt))]),
    });
    ops.len() - 1
}

pub(super) fn point2(ops: &mut Vec<AuthorOp>, x: f64, y: f64) -> usize {
    ops.push(AuthorOp::Create {
        type_name: "IfcCartesianPoint".into(),
        attributes: named(&[("Coordinates", reals(&[x, y]))]),
    });
    ops.len() - 1
}

/// `IfcRectangleProfileDef` of `xd` by `yd` (model units), centred on `(cx, cy)`.
pub(super) fn rect_profile(ops: &mut Vec<AuthorOp>, xd: f64, yd: f64, cx: f64, cy: f64) -> usize {
    let c = point2(ops, cx, cy);
    ops.push(AuthorOp::Create {
        type_name: "IfcAxis2Placement2D".into(),
        attributes: named(&[("Location", r(c))]),
    });
    let pos = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcRectangleProfileDef".into(),
        attributes: named(&[
            ("ProfileType", IV::Enum("AREA".into())),
            ("Position", r(pos)),
            ("XDim", real(xd)),
            ("YDim", real(yd)),
        ]),
    });
    ops.len() - 1
}

/// `IfcExtrudedAreaSolid` of a profile, `depth` along the element's local Z. Returns its op index.
pub(super) fn extrude(ops: &mut Vec<AuthorOp>, profile: usize, depth: f64) -> usize {
    let axes = origin_axes(ops);
    ops.push(AuthorOp::Create {
        type_name: "IfcDirection".into(),
        attributes: named(&[("DirectionRatios", reals(&[0.0, 0.0, 1.0]))]),
    });
    let d = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcExtrudedAreaSolid".into(),
        attributes: named(&[
            ("SweptArea", r(profile)),
            ("Position", r(axes)),
            ("ExtrudedDirection", r(d)),
            ("Depth", real(depth)),
        ]),
    });
    ops.len() - 1
}

/// The body of a product: the solid in a "Body" representation, assigned to the product at op `product`.
pub(super) fn body(ops: &mut Vec<AuthorOp>, s: &Site, solid: usize, product: usize) {
    ops.push(AuthorOp::ShapeRepresentation {
        context: s.context,
        items: vec![authoring_handle(solid)],
        identifier: Some("Body".into()),
        representation_type: Some("SweptSolid".into()),
    });
    let rep = ops.len() - 1;
    ops.push(AuthorOp::AssignRepresentation {
        representation: authoring_handle(rep),
        to: authoring_handle(product),
    });
}

/// Gives a body a colour of its own, its parts from 0 to 1.
pub(super) fn coloured(ops: &mut Vec<AuthorOp>, schema: &Schema, solid: usize, name: &str, rgb: [f64; 3], through: f64) {
    let mut make = |class: &str, attributes: Vec<(String, IV)>| {
        ops.push(AuthorOp::Create { type_name: class.into(), attributes });
        ops.len() - 1
    };
    let colour = make("IfcColourRgb", named(&[("Red", IV::Real(rgb[0])), ("Green", IV::Real(rgb[1])), ("Blue", IV::Real(rgb[2]))]));
    let look = make("IfcSurfaceStyleRendering", named(&[("SurfaceColour", r(colour)), ("Transparency", IV::Real(through)), ("ReflectanceMethod", IV::Enum("NOTDEFINED".into()))]));
    let mut style = make("IfcSurfaceStyle", named(&[("Name", IV::Text(name.into())), ("Side", IV::Enum("BOTH".into())), ("Styles", IV::List(vec![r(look)]))]));
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        style = make("IfcPresentationStyleAssignment", named(&[("Styles", IV::List(vec![r(style)]))]));
    }
    make("IfcStyledItem", named(&[("Item", r(solid)), ("Styles", IV::List(vec![r(style)]))]));
}

/// A local placement in the container's frame; `xdir` and `zdir` are world directions.
pub(super) fn placement(
    ops: &mut Vec<AuthorOp>,
    s: &Site,
    at: V3,
    xdir: V3,
    zdir: V3,
    relative: Option<EntityId>,
) -> Result<usize, ApiErr> {
    let (x, z) = (unit3(s.dir(xdir)), unit3(s.dir(zdir)));
    let (x, z) = x.zip(z).ok_or_else(|| bad("a direction is zero"))?;
    ops.push(AuthorOp::Placement {
        relative_to: relative,
        location: s.pt(at),
        axes: Some((z, x)),
    });
    Ok(ops.len() - 1)
}

pub(super) struct Made {
    pub(super) product: EntityId,
}

pub(super) fn run_batch(m: &mut Model, schema: &'static Schema, ops: &[AuthorOp], product_op: usize) -> Result<Made, ApiErr> {
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for the GlobalId: {e}")))?;
    let out = ifc::apply_authoring(m, schema, ops, seed).map_err(|e| err("edit_failed", e.to_string()))?;
    let product = out
        .ids
        .get(product_op)
        .copied()
        .flatten()
        .ok_or_else(|| err("internal", "the batch made no product"))?;
    Ok(Made { product })
}

pub(super) fn report(m: &Model, schema: &Schema, made: &Made, t: &mut Touched, class: &str) {
    if let Some(g) = guid(m, schema, made.product) {
        t.info.insert("guid".into(), json!(g));
        t.info.insert("class".into(), json!(class));
        t.created.push(g);
    }
}

pub(super) fn label(p: &J, default: &str) -> String {
    p.get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

pub(super) fn product_op(ops: &mut Vec<AuthorOp>, s: &Site, class: &str, name: &str, place_op: usize) -> usize {
    ops.push(AuthorOp::Product {
        type_name: class.into(),
        container: Some(s.container),
        attributes: named(&[("Name", IV::Text(name.into()))]),
        placement: Some(authoring_handle(place_op)),
        type_object: None,
        owner_history: s.owner,
    });
    ops.len() - 1
}

pub(crate) fn run(
    m: &mut Model,
    schema: &'static Schema,
    action: &str,
    target: Option<EntityId>,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    match action {
        "add_storey" => add_storey(m, schema, p, t),
        "add_wall" => super::ifc_walls::add_wall(m, schema, p, t),
        "add_boundary" => super::ifc_walls::add_boundary(m, schema, p, t),
        "add_spaces" => super::ifc_spaces::add_spaces(m, schema, p, t),
        // C27: walls of other programs become walls of SikkatuCAD
        "take_over_walls" => super::ifc_take_over::take_over_walls(m, schema, p, t),
        "write_pours" => super::ifc_pour::write_pours(m, schema, t),
        "add_slab" => add_slab(m, schema, p, t),
        "add_covering" => super::ifc_room_parts::covering(m, schema, p, t),
        "add_column" => add_column(m, schema, p, t),
        "add_beam" => add_beam(m, schema, p, t),
        "add_opening" | "add_door" | "add_window" => {
            let wall = target.ok_or_else(|| bad("an edit needs \"target\" (the GlobalId of the wall)"))?;
            add_opening(m, schema, action, wall, p, t)
        }
        "clone" => clone(m, schema, target.ok_or_else(|| bad("clone needs \"target\""))?, p, t),
        _ => Err(bad(format!("unknown action: {action}"))),
    }
}

fn add_storey(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let name = text(p, "name")?.to_string();
    let elev =
        num(p, "elevation")?.ok_or_else(|| bad("params need \"elevation\" (metres, world height of the floor)"))?;
    let s = site(m, schema, p, "building", true)?;
    if !is_a(m, schema, s.container, "IfcBuilding") && p.get("building").is_some() {
        return Err(bad("\"building\" must be the GlobalId of an IfcBuilding"));
    }
    // the storey sits at the building's own x and y: only the height is the storey's
    let lz = s.pt([0.0, 0.0, elev])[2];
    let mut ops = vec![AuthorOp::Placement {
        relative_to: s.placement,
        location: [0.0, 0.0, lz],
        axes: None,
    }];
    let attrs = named(&[
        ("Name", IV::Text(name.into())),
        ("CompositionType", IV::Enum("ELEMENT".into())),
        ("Elevation", real(elev / s.to_m)),
    ]);
    ops.push(AuthorOp::Spatial {
        type_name: "IfcBuildingStorey".into(),
        parent: s.container,
        attributes: attrs,
        placement: Some(authoring_handle(0)),
        owner_history: s.owner,
    });
    let made = run_batch(m, schema, &ops, 1)?;
    report(m, schema, &made, t, "IfcBuildingStorey");
    Ok(())
}

fn add_slab(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    // C14.5: by a room
    if p.get("space").is_some() {
        return super::ifc_room_parts::slab(m, schema, p, t);
    }
    add_flat(m, schema, p, t, "IfcSlab", None)
}

/// A flat element of an outline and a thickness: a slab, or (C14.5) a covering of a kind.
pub(super) fn add_flat(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched, class: &str, predefined: Option<&str>) -> Result<(), ApiErr> {
    let pts = p
        .get("points")
        .and_then(|x| x.as_array())
        .ok_or_else(|| bad("params need \"points\": [[x, y], ...]"))?;
    if pts.len() < 3 || pts.len() > 10_000 {
        return Err(bad("\"points\" takes 3..10000 corners"));
    }
    let pts: Vec<[f64; 2]> = pts.iter().map(|v| xy(v, "a point")).collect::<Result<_, _>>()?;
    let th = pos_num(p, "thickness")?;
    let area2: f64 = (0..pts.len())
        .map(|i| {
            let (u, v) = (pts[i], pts[(i + 1) % pts.len()]);
            u[0] * v[1] - v[0] * u[1]
        })
        .sum();
    if area2.abs() < 1e-9 {
        return Err(bad("the corners enclose no area"));
    }
    let s = site(m, schema, p, "storey", false)?;
    let z = num(p, "z")?.unwrap_or(s.container_z);
    let mut ops = Vec::new();
    let pl = placement(
        &mut ops,
        &s,
        [pts[0][0], pts[0][1], z],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        s.placement,
    )?;
    let prod = product_op(&mut ops, &s, class, &label(p, if class == "IfcSlab" { "Slab" } else { "Covering" }), pl);
    if let (Some(pt), AuthorOp::Product { attributes, .. }) = (predefined, &mut ops[prod]) {
        attributes.push(("PredefinedType".into(), IV::Enum(pt.into())));
    }
    // the outline in the slab's own frame (origin at the first corner), closed by repeating the first corner
    let origin = s.pt([pts[0][0], pts[0][1], z]);
    let mut refs = Vec::new();
    for c in pts.iter().chain(std::iter::once(&pts[0])) {
        let l = s.pt([c[0], c[1], z]);
        refs.push(IV::Ref(authoring_handle(point2(
            &mut ops,
            l[0] - origin[0],
            l[1] - origin[1],
        ))));
    }
    ops.push(AuthorOp::Create {
        type_name: "IfcPolyline".into(),
        attributes: named(&[("Points", IV::List(refs))]),
    });
    let curve = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcArbitraryClosedProfileDef".into(),
        attributes: named(&[("ProfileType", IV::Enum("AREA".into())), ("OuterCurve", r(curve))]),
    });
    let profile = ops.len() - 1;
    let solid = extrude(&mut ops, profile, s.len(th));
    body(&mut ops, &s, solid, prod);
    let made = run_batch(m, schema, &ops, prod)?;
    report(m, schema, &made, t, class);
    super::ifc_standard::put_quantities(m, schema, made.product)?;
    t.info.insert("area".into(), json!(area2.abs() / 2.0));
    Ok(())
}

fn add_column(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let at = xy(p.get("at").unwrap_or(&J::Null), "\"at\"")?;
    let (w, h) = (pos_num(p, "width")?, pos_num(p, "height")?);
    let round = p.get("round").and_then(|x| x.as_bool()).unwrap_or(false);
    let d = if round { w } else { pos_num(p, "depth")? };
    let s = site(m, schema, p, "storey", false)?;
    let z = num(p, "z")?.unwrap_or(s.container_z);
    let mut ops = Vec::new();
    let pl = placement(
        &mut ops,
        &s,
        [at[0], at[1], z],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        s.placement,
    )?;
    let prod = product_op(&mut ops, &s, "IfcColumn", &label(p, "Column"), pl);
    let profile = if round {
        let c = point2(&mut ops, 0.0, 0.0);
        ops.push(AuthorOp::Create {
            type_name: "IfcAxis2Placement2D".into(),
            attributes: named(&[("Location", r(c))]),
        });
        let pos = ops.len() - 1;
        ops.push(AuthorOp::Create {
            type_name: "IfcCircleProfileDef".into(),
            attributes: named(&[
                ("ProfileType", IV::Enum("AREA".into())),
                ("Position", r(pos)),
                ("Radius", real(s.len(w) / 2.0)),
            ]),
        });
        ops.len() - 1
    } else {
        rect_profile(&mut ops, s.len(w), s.len(d), 0.0, 0.0)
    };
    let solid = extrude(&mut ops, profile, s.len(h));
    body(&mut ops, &s, solid, prod);
    let made = run_batch(m, schema, &ops, prod)?;
    report(m, schema, &made, t, "IfcColumn");
    Ok(())
}

fn add_beam(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let a = xyz(p.get("start").unwrap_or(&J::Null), "\"start\"")?;
    let b = xyz(p.get("end").unwrap_or(&J::Null), "\"end\"")?;
    let (w, d) = (pos_num(p, "width")?, pos_num(p, "depth")?);
    let axis = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if len < 1e-6 {
        return Err(bad("a beam needs a start and an end that differ"));
    }
    // local Z runs along the beam; local X is horizontal and across it (any horizontal for a vertical beam)
    let across = if axis[0].abs() < 1e-9 && axis[1].abs() < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [-axis[1], axis[0], 0.0]
    };
    let s = site(m, schema, p, "storey", false)?;
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, a, across, axis, s.placement)?;
    let prod = product_op(&mut ops, &s, "IfcBeam", &label(p, "Beam"), pl);
    let profile = rect_profile(&mut ops, s.len(w), s.len(d), 0.0, 0.0);
    let solid = extrude(&mut ops, profile, s.len(len));
    body(&mut ops, &s, solid, prod);
    let made = run_batch(m, schema, &ops, prod)?;
    report(m, schema, &made, t, "IfcBeam");
    t.info.insert("length".into(), json!(len));
    Ok(())
}

/// A door, window or plain opening in `wall`: `{at, width, height, sill?}`; `at` is the distance from the wall's
/// start to the centre of the opening, along the wall (the local X axis of its placement).
fn add_opening(
    m: &mut Model,
    schema: &'static Schema,
    action: &str,
    wall: EntityId,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    if action == "add_opening" && super::ifc_hole::lies(m, schema, wall) {
        return super::ifc_hole::cut(m, schema, wall, p, t);
    }
    if !is_a(m, schema, wall, "IfcWall") {
        let got = m.get(wall).map(|e| e.type_name.to_string()).unwrap_or_default();
        return Err(bad(format!("the target of an opening must be a wall (IfcWall), not {got}")));
    }
    let at = num(p, "at")?
        .ok_or_else(|| bad("params need \"at\" (metres from the start of the wall to the centre of the opening)"))?;
    let (w, h) = (pos_num(p, "width")?, pos_num(p, "height")?);
    let sill = num(p, "sill")?.unwrap_or(if action == "add_window" { 0.9 } else { 0.0 });
    if sill < 0.0 {
        return Err(bad("\"sill\" must not be negative"));
    }
    let thick = num(p, "depth")?.unwrap_or(1.0);
    if thick <= 0.0 {
        return Err(bad("\"depth\" must be greater than zero"));
    }
    super::ifc_opening::check_new_opening(m, schema, wall, action, p, at, w, sill, h)?;
    // C15.2: how the door opens (nothing without "kind")
    let door_attrs = if action == "add_door" { super::ifc_door::operation_attrs(schema, p)? } else { Vec::new() };
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let to_m = units.length_to_metres;
    let container = m
        .reverse_index()
        .referrers(wall)
        .iter()
        .filter_map(|rf| m.get(rf.from).map(|e| (rf.from, e)))
        .find(|(_, e)| e.type_name.eq_ignore_ascii_case("IFCRELCONTAINEDINSPATIALSTRUCTURE"))
        .and_then(|(_, e)| e.attributes.get(5).and_then(|v| v.as_ref_id()));
    let ty = m.get(wall).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = ifc::attribute_slot(schema, &ty, "ObjectPlacement")
        .map_err(|e| bad(e.to_string()))?
        .index;
    let wall_placement = m
        .get(wall)
        .and_then(|e| e.attributes.get(slot))
        .and_then(|v| v.as_ref_id())
        .ok_or_else(|| err("not_supported_for_format", "the wall has no placement"))?;
    let context = body_context(m).ok_or_else(|| {
        err(
            "not_supported_for_format",
            "the model has no geometric representation context",
        )
    })?;
    let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        Some(
            first_of(m, "IFCOWNERHISTORY")
                .ok_or_else(|| err("not_supported_for_format", "no IfcOwnerHistory in the model"))?,
        )
    } else {
        None
    };
    let s = Site {
        container: container.unwrap_or(wall),
        placement: Some(wall_placement),
        inv: Transform::identity(),
        to_m,
        context,
        owner,
        container_z: 0.0,
    };
    let (class, name_default, rel_name) = match action {
        "add_door" => ("IfcDoor", "Door", "Door"),
        "add_window" => ("IfcWindow", "Window", "Window"),
        _ => ("", "Opening", "Opening"),
    };
    let mut ops = Vec::new();
    // the opening, in the wall's frame: X along the wall, Z up; a box that cuts through the wall
    let open_pl = {
        ops.push(AuthorOp::Placement {
            relative_to: Some(wall_placement),
            location: [s.len(at - w / 2.0), 0.0, s.len(sill)],
            axes: None,
        });
        ops.len() - 1
    };
    let mut open_attrs = named(&[
        ("Name", IV::Text(format!("{rel_name} opening").into())),
        ("ObjectPlacement", r(open_pl)),
    ]);
    if let Some(o) = s.owner {
        open_attrs.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    ops.push(AuthorOp::Create {
        type_name: "IfcOpeningElement".into(),
        attributes: open_attrs,
    });
    let open = ops.len() - 1;
    let prof = rect_profile(&mut ops, s.len(w), s.len(thick), s.len(w) / 2.0, 0.0);
    let solid = extrude(&mut ops, prof, s.len(h));
    body(&mut ops, &s, solid, open);
    let mut voids = named(&[
        ("RelatingBuildingElement", IV::Ref(wall)),
        ("RelatedOpeningElement", r(open)),
    ]);
    if let Some(o) = s.owner {
        voids.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    ops.push(AuthorOp::Create {
        type_name: "IfcRelVoidsElement".into(),
        attributes: voids,
    });
    let mut filler = None;
    if !class.is_empty() {
        // the filler shares the opening's frame; its box is a thin leaf in the wall's plane
        ops.push(AuthorOp::Placement {
            relative_to: Some(wall_placement),
            location: [s.len(at - w / 2.0), 0.0, s.len(sill)],
            axes: None,
        });
        let pl = ops.len() - 1;
        let mut fa = named(&[("Name", IV::Text(label(p, name_default).into()))]);
        fa.push(("OverallHeight".into(), real(s.len(h))));
        fa.push(("OverallWidth".into(), real(s.len(w))));
        fa.extend(door_attrs);
        ops.push(AuthorOp::Product {
            type_name: class.into(),
            container: s.container.ne(&wall).then_some(s.container),
            attributes: fa,
            placement: Some(authoring_handle(pl)),
            type_object: None,
            owner_history: s.owner,
        });
        let f = ops.len() - 1;
        let prof = rect_profile(&mut ops, s.len(w), s.len(0.06), s.len(w) / 2.0, 0.0);
        let solid = extrude(&mut ops, prof, s.len(h));
        body(&mut ops, &s, solid, f);
        let mut fills = named(&[("RelatingOpeningElement", r(open)), ("RelatedBuildingElement", r(f))]);
        if let Some(o) = s.owner {
            fills.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create {
            type_name: "IfcRelFillsElement".into(),
            attributes: fills,
        });
        filler = Some(f);
    }
    let main = filler.unwrap_or(open);
    let made = run_batch(m, schema, &ops, main)?;
    report(
        m,
        schema,
        &made,
        t,
        if class.is_empty() { "IfcOpeningElement" } else { class },
    );
    // the wall changed too (it has a new opening)
    if let Some(g) = guid(m, schema, wall) {
        if !t.changed.contains(&g) {
            t.changed.push(g);
        }
    }
    Ok(())
}

/// The property set that gives an element its SIKKATU identity. A copy is a new element, so it never carries it.
const IDENTITY_SET: &str = "SKT_Element";

/// Take the `SKT_Element` property set off a copy (and every opening and filling copied with it), as `clone` does for
/// a drawing, where the copy keeps no XDATA `SKT`. The set stays on the original: a set the copy shares with it
/// loses only the copy; one the copy owns goes with its properties.
fn drop_identity_sets(m: &mut Model, schema: &'static Schema, copies: &[EntityId]) -> Result<(), ApiErr> {
    let class = "IfcRelDefinesByProperties";
    let related = slot_of(schema, class, "RelatedObjects")?;
    let relating = slot_of(schema, class, "RelatingPropertyDefinition")?;
    // the copy, and what was copied with it: its openings and what fills them
    let mut subjects = copies.to_vec();
    let mut known: std::collections::HashSet<EntityId> = copies.iter().copied().collect();
    let mut next = 0;
    while next < subjects.len() {
        let one = subjects[next];
        next += 1;
        for slot_class in [("IfcRelVoidsElement", "RelatingBuildingElement", "RelatedOpeningElement"),
                           ("IfcRelFillsElement", "RelatingOpeningElement", "RelatedBuildingElement")] {
            let (rel_class, from, to) = slot_class;
            for rel in relations_of(m, schema, one, rel_class, from)? {
                let to_slot = slot_of(schema, rel_class, to)?;
                if let Some(other) = m.get(rel).and_then(|e| e.attributes.get(to_slot)).and_then(|v| v.as_ref_id()) {
                    if known.insert(other) {
                        subjects.push(other);
                    }
                }
            }
        }
    }
    for one in subjects {
        for rel in relations_of(m, schema, one, class, "RelatedObjects")? {
            let named = m
                .get(rel)
                .and_then(|e| e.attributes.get(relating))
                .and_then(|v| v.as_ref_id())
                .and_then(|set| ifc::root_identity(m, schema, set))
                .and_then(|w| w.name)
                == Some(IDENTITY_SET);
            if named {
                leave_list(m, schema, rel, related, one);
            }
        }
    }
    Ok(())
}

fn clone(m: &mut Model, schema: &'static Schema, id: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_a(m, schema, id, "IfcProduct") {
        return Err(err(
            "not_supported_for_format",
            "only products (walls, doors ...) can be copied",
        ));
    }
    let count = match p.get("count") {
        None | Some(J::Null) => 1,
        Some(v) => v
            .as_u64()
            .filter(|c| (1..=500).contains(c))
            .ok_or_else(|| bad("\"count\" is 1..500"))? as usize,
    };
    let d = [
        num(p, "dx")?.unwrap_or(0.0),
        num(p, "dy")?.unwrap_or(0.0),
        num(p, "dz")?.unwrap_or(0.0),
    ];
    let mut made = Vec::new();
    let mut parts = Vec::new();
    for i in 1..=count {
        let all = copy_whole(m, schema, id)?;
        let copy = all.first().ok_or_else(|| err("internal", "the copy has no id"))?.1;
        parts.extend(all[1..].iter().filter_map(|x| guid(m, schema, x.1)));
        let k = i as f64;
        if d != [0.0; 3] {
            let mut scratch = Touched::default();
            place(
                m,
                schema,
                copy,
                "move",
                &json!({"dx": d[0] * k, "dy": d[1] * k, "dz": d[2] * k}),
                &mut scratch,
            )?;
        }
        let mut with = super::ifc_embed::copy_with(m, schema, id, copy, d.map(|x| x * k))?;
        with.extend(super::ifc_layers::copy_with(m, schema, id, copy, d.map(|x| x * k))?);
        parts.extend(with.into_iter().filter_map(|one| guid(m, schema, one)));
        if let Some(g) = guid(m, schema, copy) {
            made.push(g);
        }
    }
    if let Some(first) = made.first() {
        t.info.insert("new_guid".into(), json!(first));
    }
    t.info.insert("new_guids".into(), json!(made));
    if !parts.is_empty() {
        t.info.insert("parts".into(), json!(parts.len()));
    }
    t.created.extend(made);
    t.created.extend(parts);
    Ok(())
}

/// The parts of an element: the bars and cages in its concrete, the layers of a wall, the flights of a stair.
pub(super) fn parts_of(m: &Model, schema: &Schema, id: EntityId) -> Result<Vec<EntityId>, ApiErr> {
    let mut out = Vec::new();
    for rel in relations_of(m, schema, id, "IfcRelAggregates", "RelatingObject")? {
        out.extend(super::ifc_mep::attr_refs(m, schema, rel, "RelatedObjects"));
    }
    out.retain(|p| is_a(m, schema, *p, "IfcElement"));
    Ok(out)
}

/// A copy of an element with all its parts, and theirs. The library copies one element and what fills its openings;
/// the parts are copied here, placed against the copy of their whole and bound to it by one relation. Pairs of an
/// original and its copy, the element itself first. No copy keeps the identity that SIKKATU gave the original.
pub(super) fn copy_whole(m: &mut Model, schema: &'static Schema, id: EntityId) -> Result<Vec<(EntityId, EntityId)>, ApiErr> {
    let run = |m: &mut Model, ops: &[AuthorOp]| -> Result<Vec<EntityId>, ApiErr> {
        let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for the GlobalId: {e}")))?;
        let out = ifc::apply_authoring(m, schema, ops, seed).map_err(|e| err("edit_failed", e.to_string()))?;
        let ids: Vec<EntityId> = out.ids.iter().copied().flatten().collect();
        if ids.len() == ops.len() { Ok(ids) } else { Err(err("internal", "a copy has no id")) }
    };
    let first = run(m, &[AuthorOp::CopyProduct { product: id, options: CopyProductOptions::new() }])?;
    let mut pairs = vec![(id, first[0])];
    let mut met = std::collections::HashSet::from([id, first[0]]);
    let mut next = 0;
    while next < pairs.len() {
        let (whole, copy) = pairs[next];
        next += 1;
        let parts: Vec<EntityId> = parts_of(m, schema, whole)?.into_iter().filter(|p| met.insert(*p)).collect();
        if parts.is_empty() {
            continue;
        }
        let one = CopyProductOptions::new().container(false).aggregate(false);
        let ops: Vec<AuthorOp> = parts.iter().map(|p| AuthorOp::CopyProduct { product: *p, options: one }).collect();
        let made = run(m, &ops)?;
        for (p, c) in parts.iter().zip(&made) {
            super::ifc_edit::place_in(m, schema, *c, *p, whole, copy)?;
        }
        run(m, &[AuthorOp::Aggregate { parent: copy, parts: made.clone(), owner_history: None, options: ifc::RelateOptions::default() }])?;
        pairs.extend(parts.into_iter().zip(made));
    }
    drop_identity_sets(m, schema, &pairs.iter().map(|x| x.1).collect::<Vec<_>>())?;
    Ok(pairs)
}
