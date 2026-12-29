// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! IFC session (supreme spec 6.3-6.5): read-only operations over an
//! `openbim-ifc` model. Lives next to `lib.rs`, which only decides *which*
//! document a session holds; everything IFC-specific is here so the CAD side
//! stays untouched.
//!
//! Operations (`cb_call`, JSON in / JSON out; `glb` goes through
//! `cb_call_bytes`): `ping`, `info`, `tree`, `get`, `find`, `validate`,
//! `mesh_report`, `scene`, `save`, `glb`.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use ifc::properties::{
    resolved_properties, resolved_quantities, MeasureValue, Property, PropertyValue, Quantity,
    ResolvedProperties, ResolvedQuantities, Scalar, Source,
};
use ifc::selector::{Selector, SelectorIndex};
use ifc::spatial::{SpatialKind, SpatialTree};
use ifc::{Codec, EntityId, Guid, Model, Schema, SchemaVersion};
use serde_json::{json, Map, Value};

use crate::glb::{build_glb, GlbNode, GlbOut};
use crate::render_scene::RenderScene;
use crate::view::{self, Health, Storey, ViewSource};

pub(crate) mod ifc_edit;
mod ifc_built;
pub(crate) mod ifc_author;
pub(crate) mod ifc_opening;
pub(crate) mod ifc_text;
// Stage C10: elements of any class, types, ports, systems, runs; the palette; a model from nothing
pub(crate) mod ifc_mep;
pub(crate) mod ifc_network;
mod ifc_mep_rules;
mod ifc_find;
mod ifc_follow;
mod ifc_route;
pub(crate) mod ifc_new;
pub(crate) mod ifc_palette;
pub(crate) mod ifc_shape;
pub(crate) mod ifc_penetration;
pub(crate) mod ifc_sleeve;
pub(crate) mod ifc_elevation;
mod ifc_layers;
pub(crate) mod ifc_mount;
pub(crate) mod ifc_room_parts;
pub(crate) mod ifc_storey_copy;
pub(crate) mod ifc_stair_body;
pub(crate) mod ifc_stairs;
pub(crate) mod ifc_build;
pub(crate) mod ifc_walls;
pub(crate) mod ifc_take_over;
pub(crate) mod ifc_spaces;
pub(crate) use ifc_spaces::between;
pub(crate) mod ifc_report;
pub(crate) mod ifc_takeoff;
mod ifc_curve;
mod ifc_bar;
mod ifc_bar_check;
mod ifc_bar_lie;
mod ifc_bar_lay;
mod ifc_bar_list;
mod ifc_bar_region;
mod ifc_bar_rule;
mod ifc_bar_stair;
mod ifc_bar_turn;
mod ifc_lay_rebar;
mod ifc_norm;
mod ifc_position;
mod ifc_prism;
mod ifc_hole;
mod ifc_resize;
mod ifc_bar_follow;
mod ifc_concrete;
mod ifc_axes;
mod ifc_plan;
mod ifc_drawings;
mod ifc_stair_view;
mod ifc_formwork;
mod ifc_embed;
mod ifc_nodes;
mod ifc_joint;
mod ifc_pour;
mod ifc_site;
mod ifc_skin;
mod ifc_sheets;
pub(crate) mod ifc_strength;
mod ifc_sun;
mod ifc_rebar;
mod ifc_look;
pub(crate) mod ifc_check_rooms;
pub(crate) mod ifc_standard;
pub(crate) mod ifc_check;
pub(crate) mod ifc_clash;
mod ifc_ids;
pub(crate) mod ifc_house;
pub(crate) mod ifc_loads;
pub(crate) mod ifc_results;
pub(crate) mod ifc_compare;
pub(crate) mod ifc_door;

/// `(code, message)` as in `api.rs`; codes are the fixed set of spec 8.4.
pub type ApiErr = (String, String);

/// The bytes of a model for the file `target`: an archive when its name asks for one.
fn packed<'a>(target: &str, bytes: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
    let path = std::path::Path::new(target);
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ifczip")) {
        return bytes.into();
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned() + ".ifc";
    crate::notes::zip_write(&[(name, bytes.to_vec())]).into()
}

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

/// An opened IFC file. A clone shares what was built from the model (the bodies, the tree of storeys): it costs the copy
/// of the entities.
#[derive(Clone)]
pub struct IfcDoc {
    model: Model,
    schema: &'static Schema,
    schema_token: String,
    tree: Arc<SpatialTree>,
    props: OnceLock<Arc<ResolvedProperties>>,
    quants: OnceLock<Arc<ResolvedQuantities>>,
    /// Every product mesh, built on first use.
    meshes: OnceLock<Arc<ifc_built::Meshes>>,
    /// The same meshes as `Draw`s for the renderers (phase 4), built on first use.
    render: OnceLock<Arc<RenderScene>>,
    /// The scene with doors and windows cut out of their hosts (net geometry).
    render_net: OnceLock<Arc<ifc_built::NetScene>>,
    /// What was built before the last edits: the next building takes over what they did not reach.
    built: Option<ifc_built::Built>,
    /// The positions of the reinforcement, read on first use.
    steel: OnceLock<Arc<ifc_position::Steelwork>>,
    /// The elements with the steps of their bars, in the language that they were asked for first.
    site: OnceLock<Arc<crate::site::Site>>,
}

/// `ISO-10303-21` in the first bytes (after optional BOM / whitespace).
pub fn looks_like_ifc(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(256)];
    let mut i = 0;
    if head.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    while i < head.len() && head[i].is_ascii_whitespace() {
        i += 1;
    }
    head[i..].starts_with(b"ISO-10303-21")
}

/// The model in an archive (`.ifcZIP`, or a plain `.zip` round an `.ifc`): the archive holds one model.
pub fn unpacked(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let is_model = |n: &str| n.to_ascii_lowercase().ends_with(".ifc") && !n.starts_with("__MACOSX/");
    let mut found = crate::notes::zip_read_some(bytes, is_model).map_err(|e| format!("a damaged archive (.ifcZIP): {e}"))?;
    match found.len() {
        1 => Ok(found.remove(0).1),
        0 => Err("the archive holds no .ifc model".into()),
        n => Err(format!("the archive holds {n} models: unpack it and open one of them")),
    }
}

/// Other containers an IFC model travels in. They are not read (yet); naming
/// them gives the user a reason instead of a DXF parser error.
pub fn unsupported_ifc_container(bytes: &[u8]) -> Option<&'static str> {
    let head = &bytes[..bytes.len().min(256)];
    let mut i = if head.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    while i < head.len() && head[i].is_ascii_whitespace() {
        i += 1;
    }
    if head[i..].starts_with(b"<?xml") || head[i..].starts_with(b"<ifc") {
        return Some("ifcXML is not supported: export the model as .ifc (STEP)");
    }
    None
}

impl IfcDoc {
    pub fn open(bytes: Vec<u8>) -> Result<IfcDoc, String> {
        let model = ifc::StepCodec
            .read_owned(bytes)
            .map_err(|e| format!("ifc: {e}"))?;
        let token = model
            .header()
            .schema_token()
            .ok_or_else(|| "ifc: the file declares no FILE_SCHEMA".to_string())?
            .to_string();
        let version = SchemaVersion::from_header_token(&token)
            .ok_or_else(|| format!("ifc: schema {token} is not supported"))?;
        let schema = ifc::schema::for_version(version)
            .map_err(|e| format!("ifc: schema {token} is not bundled: {e}"))?;
        let tree = Arc::new(SpatialTree::build(&model));
        Ok(IfcDoc {
            model,
            schema,
            schema_token: token,
            tree,
            props: OnceLock::new(),
            quants: OnceLock::new(),
            meshes: OnceLock::new(),
            render: OnceLock::new(),
            render_net: OnceLock::new(),
            steel: OnceLock::new(),
            site: OnceLock::new(),
            built: None,
        })
    }

    // ---------------------------------------------------------------- naming

    fn class_name(&self, type_name: &str) -> String {
        self.schema
            .entity(type_name)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| type_name.to_string())
    }

    fn ident(&self, id: EntityId) -> Value {
        let class = self.model.get(id).map(|e| self.class_name(&e.type_name));
        let who = ifc::root_identity(&self.model, self.schema, id);
        json!({
            "id": id.0,
            "guid": who.and_then(|w| w.global_id),
            "class": class,
            "name": who.and_then(|w| w.name),
        })
    }

    fn guid_of(&self, id: EntityId) -> Option<String> {
        ifc::root_identity(&self.model, self.schema, id)
            .and_then(|w| w.global_id)
            .map(str::to_string)
    }

    /// `to_metre` of the project length unit, with the unit's name.
    fn length_unit(&self) -> Option<(String, f64)> {
        let unit = ifc::properties::exact_project_unit(&self.model, "LENGTHUNIT").ok()?;
        let u = ifc::properties::resolve_unit(&self.model, unit).ok()?;
        Some((u.name.to_string(), u.mantissa * 10f64.powi(u.decimal_exponent)))
    }

    /// The building storey that contains `id`, directly, through a space or in what `id` is a part of.
    fn storey_of(&self, id: EntityId) -> Option<EntityId> {
        // Elements are not tree nodes: start at their container. A bar is contained nowhere, its slab is.
        let mut current = Some(id).filter(|i| self.tree.node(*i).is_some());
        let mut at = id;
        for _ in 0..16 {
            if current.is_some() {
                break;
            }
            current = self.tree.container_of(at);
            match ifc_takeoff::whole_of(&self.model, self.schema, at) {
                Some(whole) => at = whole,
                None => break,
            }
        }
        let mut guard = 0;
        while let Some(c) = current {
            let node = self.tree.node(c)?;
            if node.kind == SpatialKind::Storey {
                return Some(c);
            }
            guard += 1;
            if guard > 64 {
                return None; // cyclic containment in a broken file
            }
            current = node.parent;
        }
        None
    }

    fn name_of(&self, id: EntityId) -> Option<String> {
        ifc::root_identity(&self.model, self.schema, id)
            .and_then(|w| w.name)
            .map(str::to_string)
    }

    // -------------------------------------------------------------- dispatch

    pub fn dispatch(&self, request: &str, session_id: u64) -> Result<Value, ApiErr> {
        let v: Value =
            serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
        let op = v
            .get("op")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("bad_args", "missing \"op\" field"))?;
        match op {
            "ping" => Ok(json!({"pong": true, "session": session_id})),
            "info" => Ok(self.op_info()),
            "tree" => Ok(self.op_tree()),
            "get" => self.op_get(&v),
            "find" => self.op_find(&v),
            "validate" => self.op_validate(),
            "mesh_report" => Ok(self.op_mesh_report(&v)),
            "scene" => Ok(self.op_scene()),
            "save" => self.op_save(&v),
            // Phase 5: reading ops shared with drawings.
            "bbox" => view::bbox_op(self, &v),
            "pick" => view::pick_op(self, &v),
            "units_report" => Ok(self.op_units_report()),
            // Phase 4: the reply JSON; the picture itself comes through cb_call_bytes.
            "view" => view::view(self, &v).map(|o| o.reply()),
            "view_set" => view::view_set(self, &v).map(|o| o.reply()),
            "mesh_buffers" => view::mesh_buffers(self, &v).map(|(meta, _)| meta),
            "glb" => {
                // The bytes themselves travel through cb_call_bytes; here the
                // caller learns whether the request is valid and how big it is.
                let out = self.build_glb_op(&v)?;
                Ok(json!({"binary": true, "bytes": out.bytes.len(), "nodes": out.nodes,
                          "skipped": out.skipped, "fetch_with": "cb_call_bytes"}))
            }
            "extract_texts" => Ok(self.op_extract_texts()),
            // an edit: the session runs it (`api_global::run_op`), so that it is one step of the history
            "apply_texts" => Err(err("bad_args", "apply_texts changes the model: call it on a session")),
            "sketch" => Err(err("not_supported_for_format", "not a drawing: a house sketch is a DXF drawing (new_dxf with \"template\": \"house_sketch\")")),
            "layouts" => Err(err("not_supported_for_format", "not a drawing: an IFC model has no paper layouts")),
            "sheet_check" | "stamp_about" | "blocks" | "measure" | "line_circles" | "select" | "find_text" | "find_walls" | "preview" | "plot" => Err(err(
                "not_supported_for_format",
                "not a drawing: an IFC model has no blocks, and its elements are measured by their properties (get)",
            )),
            "linetypes" => Err(err("not_supported_for_format", "not a drawing: an IFC model has no linetypes")),
            // Stage C10: ports, networks and systems (`ifc_mep.rs`)
            "ports" => {
                let id = self.resolve(&v)?;
                ifc_mep::op_ports(&self.model, self.schema, id)
            }
            "trace" => {
                let id = self.resolve(&v)?;
                let limit = v.get("limit").and_then(|x| x.as_u64()).unwrap_or(5000).clamp(1, 100_000) as usize;
                ifc_mep::op_trace(&self.model, self.schema, id, limit)
            }
            "systems" => Ok(ifc_mep::op_systems(&self.model, self.schema, v.get("members").and_then(|x| x.as_bool()).unwrap_or(false))),
            "storeys" => ifc_mep::op_storeys(&self.model, self.schema),
            "find_route" => ifc_mep::op_find_route(&self.model, self.schema, &v),
            "port_at" => ifc_network::op_port_at(&self.model, self.schema, &v),
            "mep_check" => {
                let tol = v.get("tol").and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x >= 0.0).unwrap_or(ifc_mep::GAP_TOL);
                ifc_mep::op_mep_check(&self.model, self.schema, tol)
            }
            // Stage C16, C17, C18.5
            "model_check" => ifc_check::op_model_check(&self.model, self.schema, &v, Some(self)),
            // the model against a file of requirements (IDS)
            "ids_check" => self.ids_check(&v, None),
            "penetrations" => ifc_penetration::op_penetrations(&self.model, self.schema, &v),
            "penetration_table" => ifc_penetration::op_table(&self.model, self.schema, &v),
            "stair_measure" => ifc_stairs::op_measure(&self.model, self.schema, &v),
            // C14.2: the layers of the walls as bands of a cut, for the screen's own section
            "section_bands" => {
                let sc = self.render_scene();
                let list: Vec<Value> = sc
                    .draws
                    .iter()
                    .zip(sc.infos.iter())
                    .filter_map(|(d, i)| d.bands.as_ref().map(|b| json!({"guid": i.guid, "normal": b.normal, "edges": b.edges, "rgb": b.rgb})))
                    .collect();
                Ok(json!({"bands": list, "total": list.len()}))
            }
            "wall_elevations" => ifc_elevation::op_elevations(&self.model, self.schema, &v),
            "wall_sheets" => ifc_elevation::op_sheets(&self.model, self.schema, &v),
            // Stage C14
            "spaces_detect" => ifc_spaces::op_detect(&self.model, self.schema, &v),
            "rooms" => ifc_spaces::op_rooms(&self.model, self.schema, &v),
            "standard_sets" => {
                let id = self.resolve(&v)?;
                Ok(json!({
                    "guid": self.guid_of(id),
                    "edition": ifc_standard::edition(self.schema),
                    "sets": ifc_standard::sets_for(&self.model, self.schema, id),
                }))
            }
            "pours" => self.op_pours(&v),
            "site" => crate::site::reply(&*self.site_in(crate::site::lang_of(&v))?, &v, &crate::site::Known::default()),
            "formwork" => self.op_formwork(&v),
            "element_sizes" => {
                let id = self.resolve(&v)?;
                ifc_resize::op_element_sizes(&self.model, self.schema, id)
            }
            "rebar_rule" => {
                let id = self.resolve(&v)?;
                ifc_lay_rebar::op_rebar_rule(self, id)
            }
            "quick_report" => {
                let id = self.resolve(&v)?;
                ifc_report::op_quick_report(&self.model, self.schema, id)
            }
            "paint" => view::paint(self, &v),
            "color_options" => ViewSource::color_options(self),
            "takeoff" => ifc_takeoff::op_takeoff(&self.model, self.schema, &v, &|r| self.boards(r).map(|b| b.0)),
            "rebar" => self.op_rebar(&v),
            "rebar_check" => self.op_rebar_check(&v),
            "rebar_schedule" => self.op_rebar_schedule(&v, None),
            "sun" => {
                let scene = self.render_scene_net().map_or_else(|| self.render_scene(), |n| &n.scene);
                ifc_sun::op_sun(&self.model, self.schema, scene, &v)
            }
            "plan_sheet" => {
                let scene = self.render_scene_net().map_or_else(|| self.render_scene(), |n| &n.scene);
                ifc_plan::op_plan_sheet(&self.model, self.schema, scene, &v)
            }
            "grid_axes" => ifc_axes::op_axes(&self.model, self.schema, &ifc_axes::axes_of(&self.model, self.schema), &self.render_scene().bbox, &v),
            "summary" => Ok(self.op_summary()),
            _ => Err(err("bad_args", format!("unknown op: {op}"))),
        }
    }

    /// Binary operations (`cb_call_bytes`): `glb`, `view`, `view_set`, `mesh_buffers`.
    pub fn dispatch_bytes(&self, request: &str) -> Result<Vec<u8>, ApiErr> {
        let v: Value =
            serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
        match v.get("op").and_then(|x| x.as_str()) {
            Some("glb") => self.build_glb_op(&v).map(|o| o.bytes),
            Some("view") => view::view(self, &v).map(|o| o.bundle()),
            Some("view_set") => view::view_set(self, &v).map(|o| o.bundle()),
            Some("mesh_buffers") => view::mesh_buffers(self, &v).map(|(_, bytes)| bytes),
            Some(other) => Err(err("bad_args", format!("{other} does not return bytes"))),
            None => Err(err("bad_args", "missing \"op\" field")),
        }
    }

    fn resolve(&self, v: &Value) -> Result<EntityId, ApiErr> {
        if let Some(text) = v.get("guid").and_then(|x| x.as_str()) {
            let guid = Guid::parse(text)
                .ok_or_else(|| err("bad_args", format!("{text} is not a GlobalId")))?;
            // the model keeps this index through every edit
            let is_root = |id: &&EntityId| self.model.get(**id).is_some_and(|e| self.schema.is_a(&e.type_name, "IfcRoot"));
            let found: Vec<EntityId> = self.model.global_id_candidates(&guid).iter().filter(is_root).copied().collect();
            return match found.as_slice() {
                [id] => Ok(*id),
                [] => Err(err("not_found", format!("no entity with guid {text}"))),
                more => Err(err("bad_args", format!("guid {text} is not unique ({} entities)", more.len()))),
            };
        }
        if let Some(n) = v.get("id").and_then(|x| x.as_u64()) {
            let id = EntityId(n);
            return if self.model.contains(id) {
                Ok(id)
            } else {
                Err(err("not_found", format!("no entity #{n}")))
            };
        }
        Err(err("bad_args", "need \"guid\" or \"id\""))
    }

    // ------------------------------------------------------------------ info

    /// C18.5 `summary`: the model in short, for an agent to start from: storeys with their elements by class, systems
    /// with their size, and the findings of `mep_check` and `model_check` by code. Then `find` and `get`.
    fn op_summary(&self) -> Value {
        let m = &self.model;
        let mut per: BTreeMap<u64, (EntityId, BTreeMap<String, usize>)> = BTreeMap::new();
        let mut loose: BTreeMap<String, usize> = BTreeMap::new();
        for id in ifc_penetration::ids_of(m, self.schema, "IfcElement") {
            let class = m.get(id).map(|e| self.class_name(&e.type_name)).unwrap_or_default();
            if class == "IfcOpeningElement" {
                continue;
            }
            match self.storey_of(id) {
                Some(s) => {
                    let e = per.entry(s.0).or_insert_with(|| (s, BTreeMap::new()));
                    *e.1.entry(class).or_insert(0) += 1;
                }
                None => *loose.entry(class).or_insert(0) += 1,
            }
        }
        let elevation: HashMap<EntityId, f64> =
            self.storey_list().into_iter().map(|(z, id)| (id, z.unwrap_or(0.0))).collect();
        let mut storeys: Vec<(f64, Value)> = per
            .into_values()
            .map(|(id, classes)| {
                let z = elevation.get(&id).copied().unwrap_or(0.0);
                let total: usize = classes.values().sum();
                let mut v = self.ident(id);
                v["elevation_m"] = json!(z);
                v["elements"] = json!(total);
                v["classes"] = json!(classes);
                (z, v)
            })
            .collect();
        storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let counts = |r: Result<Value, ApiErr>| match r {
            Ok(v) => json!({"errors": v["errors"], "warnings": v["warnings"], "counts": v["counts"]}),
            Err(e) => json!({"error": e.1}),
        };
        json!({
            "schema": self.schema_token,
            "length_unit": self.length_unit().map(|(name, k)| json!({"name": name, "to_metre": k})),
            "storeys": storeys.into_iter().map(|x| x.1).collect::<Vec<_>>(),
            "outside_storeys": loose,
            "systems": ifc_mep::op_systems(m, self.schema, false)["systems"].clone(),
            "mep_check": counts(ifc_mep::op_mep_check(m, self.schema, ifc_mep::GAP_TOL)),
            "model_check": counts(ifc_check::op_model_check(m, self.schema, &json!({"rebar": false}), Some(self))),
            "next": ["find", "get"],
        })
    }

    /// The model against a file of requirements (IDS): `bytes`, or `text` of the request.
    pub(crate) fn ids_check(&self, v: &Value, bytes: Option<&[u8]>) -> Result<Value, ApiErr> {
        ifc_ids::op_ids_check(&self.model, self.schema, &self.schema_token, v, bytes)
    }

    fn op_info(&self) -> Value {
        let mut classes: Vec<(String, usize)> = self
            .model
            .type_histogram()
            .into_iter()
            .map(|(name, n)| (self.class_name(name), n))
            .collect();
        classes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let unit = self.length_unit();

        let storeys = self.storey_list();
        let storeys: Vec<Value> = storeys
            .into_iter()
            .map(|(elev, id)| {
                let mut v = self.ident(id);
                v["elevation_m"] = json!(elev);
                v
            })
            .collect();

        let project = self
            .tree
            .of_kind(SpatialKind::Project)
            .next()
            .map(|n| self.ident(n.id));
        json!({
            "format": "ifc",
            "schema": self.schema_token,
            "entities": self.model.len(),
            "project": project,
            "length_unit": unit.map(|(name, k)| json!({"name": name, "to_metre": k})),
            "sites": self.tree.of_kind(SpatialKind::Site).count(),
            "buildings": self.tree.of_kind(SpatialKind::Building).count(),
            "storeys": storeys,
            "classes": classes.into_iter()
                .map(|(c, n)| json!({"class": c, "count": n}))
                .collect::<Vec<_>>(),
            "read_diagnostics": self.model.diagnostics().len(),
            "complete": self.model.is_complete(),
        })
    }

    /// Storeys with their elevation in metres, lowest first (unknown last).
    fn storey_list(&self) -> Vec<(Option<f64>, EntityId)> {
        let to_m = self.length_unit().map(|u| u.1);
        let mut storeys: Vec<(Option<f64>, EntityId)> = self
            .tree
            .of_kind(SpatialKind::Storey)
            .map(|n| {
                let elevation = ifc::attribute_by_name(&self.model, self.schema, n.id, "Elevation")
                    .ok()
                    .flatten()
                    .and_then(|v| v.unwrap_typed().as_f64())
                    .zip(to_m)
                    .map(|(e, k)| e * k);
                (elevation, n.id)
            })
            .collect();
        storeys.sort_by(|a, b| {
            a.0.unwrap_or(f64::INFINITY)
                .partial_cmp(&b.0.unwrap_or(f64::INFINITY))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        });
        storeys
    }

    // ------------------------------------------------------------------ tree

    fn kind_name(kind: SpatialKind) -> &'static str {
        match kind {
            SpatialKind::Project => "project",
            SpatialKind::Site => "site",
            SpatialKind::Building => "building",
            SpatialKind::Storey => "storey",
            SpatialKind::Space => "space",
            SpatialKind::Element => "element",
            _ => "container",
        }
    }

    fn tree_node(&self, id: EntityId, depth: usize, seen: &mut HashSet<EntityId>) -> Value {
        let mut v = self.ident(id);
        let Some(node) = self.tree.node(id) else {
            return v;
        };
        v["kind"] = json!(Self::kind_name(node.kind));
        if depth >= 32 || !seen.insert(id) {
            return v; // a cyclic or absurdly deep file must not hang the app
        }
        v["children"] = Value::Array(
            node.children
                .iter()
                .map(|c| self.tree_node(*c, depth + 1, seen))
                .collect(),
        );
        v["elements"] = Value::Array(node.elements.iter().map(|e| self.ident(*e)).collect());
        v
    }

    fn op_tree(&self) -> Value {
        let mut seen = HashSet::new();
        let roots: Vec<Value> = self
            .tree
            .roots()
            .iter()
            .map(|r| self.tree_node(*r, 0, &mut seen))
            .collect();
        json!({
            "roots": roots,
            "orphans": self.tree.orphans().len(),
            "anomalies": self.tree.anomalies().len(),
        })
    }

    // ------------------------------------------------------------------- get

    fn value_json(v: &ifc::Value) -> Value {
        match v {
            ifc::Value::Null => Value::Null,
            ifc::Value::Derived => json!("*"),
            ifc::Value::Bool(b) => json!(b),
            ifc::Value::LogicalUnknown => json!("UNKNOWN"),
            ifc::Value::Integer(i) => json!(i),
            ifc::Value::Real(r) => json!(r),
            ifc::Value::Text(t) => json!(&**t),
            ifc::Value::Binary(b) => json!(&**b),
            ifc::Value::Enum(e) => json!(&**e),
            ifc::Value::Ref(id) => json!(id.to_string()),
            ifc::Value::List(items) => Value::Array(items.iter().map(Self::value_json).collect()),
            ifc::Value::Typed { type_name, value } => {
                json!({"type": &**type_name, "value": Self::value_json(value)})
            }
        }
    }

    fn scalar_json(s: &Scalar) -> Value {
        match s {
            Scalar::Bool(b) => json!(b),
            Scalar::LogicalUnknown => json!("UNKNOWN"),
            Scalar::Integer(i) => json!(i),
            Scalar::Real(r) => json!(r),
            Scalar::Text(t) | Scalar::Enum(t) | Scalar::Binary(t) => json!(&**t),
        }
    }

    fn measure_json(m: &MeasureValue) -> Value {
        json!({"value": Self::scalar_json(&m.scalar), "measure": m.measure.as_deref()})
    }

    fn opt_measure(m: &Option<MeasureValue>) -> Value {
        m.as_ref().map(Self::measure_json).unwrap_or(Value::Null)
    }

    fn property_json(p: &Property) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(p.id.0));
        o.insert("name".into(), json!(p.name.as_deref()));
        if let Some(d) = &p.description {
            o.insert("description".into(), json!(&**d));
        }
        match &p.value {
            PropertyValue::Single { value, .. } => {
                o.insert("kind".into(), json!("single"));
                o.insert("value".into(), Self::opt_measure(value));
            }
            PropertyValue::Enumerated { values, .. } => {
                o.insert("kind".into(), json!("enumerated"));
                o.insert(
                    "values".into(),
                    Value::Array(values.iter().map(Self::measure_json).collect()),
                );
            }
            PropertyValue::Bounded { upper, lower, set_point, .. } => {
                o.insert("kind".into(), json!("bounded"));
                o.insert("upper".into(), Self::opt_measure(upper));
                o.insert("lower".into(), Self::opt_measure(lower));
                o.insert("set_point".into(), Self::opt_measure(set_point));
            }
            PropertyValue::List { values, .. } => {
                o.insert("kind".into(), json!("list"));
                o.insert(
                    "values".into(),
                    Value::Array(values.iter().map(Self::measure_json).collect()),
                );
            }
            PropertyValue::Table { defining, defined, .. } => {
                o.insert("kind".into(), json!("table"));
                o.insert(
                    "defining".into(),
                    Value::Array(defining.iter().map(Self::measure_json).collect()),
                );
                o.insert(
                    "defined".into(),
                    Value::Array(defined.iter().map(Self::measure_json).collect()),
                );
            }
            PropertyValue::Reference { usage, reference } => {
                o.insert("kind".into(), json!("reference"));
                o.insert("usage".into(), json!(usage.as_deref()));
                o.insert("reference".into(), json!(reference.map(|r| r.0)));
            }
            PropertyValue::Complex { usage, properties } => {
                o.insert("kind".into(), json!("complex"));
                o.insert("usage".into(), json!(usage.as_deref()));
                o.insert(
                    "properties".into(),
                    Value::Array(properties.iter().map(Self::property_json).collect()),
                );
            }
            PropertyValue::Unsupported { type_name } => {
                o.insert("kind".into(), json!("unsupported"));
                o.insert("type".into(), json!(&**type_name));
            }
        }
        Value::Object(o)
    }

    fn quantity_json(q: &Quantity) -> Value {
        match q {
            Quantity::Simple { id, name, kind, value, formula, .. } => json!({
                "id": id.0, "name": name.as_deref(), "kind": format!("{kind:?}").to_lowercase(),
                "value": value, "formula": formula.as_deref(),
            }),
            Quantity::Unresolved { id, name, kind, reason, .. } => json!({
                "id": id.0, "name": name.as_deref(), "kind": format!("{kind:?}").to_lowercase(),
                "value": Value::Null, "unresolved": format!("{reason:?}"),
            }),
            Quantity::Complex { id, name, quantities, .. } => json!({
                "id": id.0, "name": name.as_deref(), "kind": "complex",
                "quantities": quantities.iter().map(Self::quantity_json).collect::<Vec<_>>(),
            }),
            Quantity::Unsupported { id, type_name } => json!({
                "id": id.0, "kind": "unsupported", "type": &**type_name,
            }),
            _ => json!({"kind": "other"}),
        }
    }

    fn source_json(s: &Source) -> Value {
        match s {
            Source::Occurrence => json!("occurrence"),
            Source::Type(t) => json!({"type_id": t.0}),
        }
    }

    fn op_get(&self, req: &Value) -> Result<Value, ApiErr> {
        let id = self.resolve(req)?;
        let entity = self
            .model
            .get(id)
            .ok_or_else(|| err("not_found", format!("no entity {id}")))?;
        let mut out = self.ident(id);

        // Attributes: every explicit slot the release declares for the class.
        let mut attributes = Vec::new();
        match ifc::attribute_slots(self.schema, &entity.type_name) {
            Ok(slots) => {
                for slot in slots {
                    let value = entity
                        .attribute(slot.index)
                        .map(Self::value_json)
                        .unwrap_or(Value::Null);
                    attributes.push(json!({
                        "name": slot.name, "type": slot.type_name, "value": value,
                    }));
                }
            }
            Err(_) => {
                for (i, v) in entity.attributes.iter().enumerate() {
                    attributes.push(json!({"name": format!("[{i}]"), "value": Self::value_json(v)}));
                }
            }
        }
        out["attributes"] = Value::Array(attributes);

        let props = self.props.get_or_init(|| Arc::new(resolved_properties(&self.model).0));
        out["property_sets"] = Value::Array(
            props
                .get(&id)
                .map(|sets| {
                    sets.iter()
                        .map(|r| {
                            json!({
                                "id": r.set.id.0,
                                "name": r.set.name.as_deref(),
                                "source": Self::source_json(&r.source),
                                "properties": r.set.properties.iter()
                                    .map(Self::property_json).collect::<Vec<_>>(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
        let quants = self.quants.get_or_init(|| Arc::new(resolved_quantities(&self.model).0));
        out["quantity_sets"] = Value::Array(
            quants
                .get(&id)
                .map(|sets| {
                    sets.iter()
                        .map(|r| {
                            json!({
                                "id": r.set.id.0,
                                "name": r.set.name.as_deref(),
                                "method": r.set.method.as_deref(),
                                "source": Self::source_json(&r.source),
                                "quantities": r.set.quantities.iter()
                                    .map(Self::quantity_json).collect::<Vec<_>>(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );

        out["type"] = match ifc::type_of(&self.model, self.schema, id) {
            Ok(Some(t)) => self.ident(t),
            _ => Value::Null,
        };
        out["container"] = self
            .tree
            .container_of(id)
            .map(|c| self.ident(c))
            .unwrap_or(Value::Null);
        out["storey"] = self
            .storey_of(id)
            .map(|s| self.ident(s))
            .unwrap_or(Value::Null);
        // Where the element stands, as move and rotate take it: the origin of its placement in the world (metres) and
        // the turn of its x axis about the vertical, counter-clockwise from the world x axis (degrees); rotate turns
        // about this origin when it is given no other point. Null for what has no placement.
        out["placement"] = (|| {
            if !ifc_edit::is_a(&self.model, self.schema, id, "IfcProduct") {
                return None;
            }
            let units = ifc::geometry::units::resolve(&self.model).ok()?;
            let w = ifc::product_world_transform(&self.model, &units, id).ok()?;
            let x = w.basis[0];
            Some(json!({"origin": w.origin, "angle": x[1].atan2(x[0]).to_degrees()}))
        })()
        .unwrap_or(Value::Null);
        // C15.2: how a door opens
        if ifc_edit::is_a(&self.model, self.schema, id, "IfcDoor") {
            out["door"] = ifc_door::kind_of(&self.model, self.schema, id);
        }
        out["openings"] = Value::Array(
            ifc::openings_of(&self.model, self.schema, id)
                .unwrap_or_default()
                .into_iter()
                .map(|o| {
                    let mut v = self.ident(o);
                    v["fillings"] = Value::Array(
                        ifc::fillings_of(&self.model, self.schema, o)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|f| self.ident(f))
                            .collect(),
                    );
                    v
                })
                .collect(),
        );
        Ok(out)
    }

    // ------------------------------------------------------------------ find

    fn op_find(&self, req: &Value) -> Result<Value, ApiErr> {
        if req.get("selector").is_none() && ["text", "storey", "kinds"].iter().any(|k| req.get(k).is_some()) {
            return self.find_by_words(req);
        }
        let text = req
            .get("selector")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("bad_args", "need \"selector\" (string), or \"text\", \"storey\" or \"kinds\""))?;
        let limit = req
            .get("limit")
            .and_then(|x| x.as_u64())
            .unwrap_or(1000)
            .min(20_000) as usize;
        let selector =
            Selector::parse(text).map_err(|e| err("bad_args", format!("selector: {e}")))?;
        let ids = SelectorIndex::new(&self.model, self.schema)
            .select(&selector)
            .map_err(|e| err("bad_args", format!("selector: {e}")))?;
        let items: Vec<Value> = ids.iter().take(limit).map(|id| self.ident(*id)).collect();
        Ok(json!({"total": ids.len(), "returned": items.len(), "items": items}))
    }

    // -------------------------------------------------------------- validate

    /// What the rules of the schema for geometry say of the model: a direction of no length, an axis along the direction
    /// that it is told by, a circle without a radius. `known`: the rules that the other check has named already.
    fn broken_geometry(&self, known: &HashSet<(Option<EntityId>, String)>) -> Vec<ifc::geometry::rules::RuleViolation> {
        let mut all = ifc::geometry::rules::validate_model(&self.model);
        all.retain(|v| !known.contains(&(Some(v.entity), v.rule.to_string())));
        all
    }

    /// A broken rule of geometry in the words of the other findings.
    fn geometry_finding(&self, v: &ifc::geometry::rules::RuleViolation) -> Value {
        json!({
            "id": v.entity.0,
            "guid": self.element_of(v.entity).and_then(|e| self.guid_of(e)),
            "rule": format!("geometry.{}.{}", v.type_name, v.rule),
            "severity": "error",
            "path": v.entity.to_string(),
            "msg": v.detail,
        })
    }

    /// The element that an entity of geometry belongs to, when it belongs to one alone.
    fn element_of(&self, id: EntityId) -> Option<EntityId> {
        let (mut seen, mut at) = (HashSet::from([id]), vec![id]);
        for _ in 0..16 {
            let mut next = Vec::new();
            let mut found = HashSet::new();
            for e in at {
                for r in self.model.reverse_index().referrers(e) {
                    if ifc_edit::is_a(&self.model, self.schema, r.from, "IfcProduct") {
                        found.insert(r.from);
                    } else if seen.insert(r.from) {
                        next.push(r.from);
                    }
                }
            }
            if !found.is_empty() || next.is_empty() || next.len() > 1000 {
                return found.iter().next().copied().filter(|_| found.len() == 1);
            }
            at = next;
        }
        None
    }

    fn op_validate(&self) -> Result<Value, ApiErr> {
        let report = ifc::validate::validate_declared(&self.model)
            .map_err(|e| err("not_supported_for_format", format!("validate: {e}")))?;
        let cap = 500usize;
        let (mut errors, mut warnings) = (Vec::new(), Vec::new());
        let (mut n_err, mut n_warn) = (0usize, 0usize);
        let mut known = HashSet::new();
        for f in report.findings() {
            let entity = match &f.path {
                ifc::validate::Path::Entity(id) => Some(*id),
                ifc::validate::Path::Attribute { entity, .. } => Some(*entity),
                _ => None,
            };
            known.insert((entity, f.rule.rsplit('.').next().unwrap_or_default().to_string()));
            let item = json!({
                "id": entity.map(|e| e.0),
                "guid": entity.and_then(|e| self.guid_of(e)),
                "rule": f.rule,
                "severity": f.severity.to_string(),
                "path": f.path.to_string(),
                "msg": f.message,
            });
            match f.severity {
                ifc::validate::Severity::Error | ifc::validate::Severity::EvaluationError => {
                    n_err += 1;
                    if errors.len() < cap {
                        errors.push(item);
                    }
                }
                ifc::validate::Severity::Warning => {
                    n_warn += 1;
                    if warnings.len() < cap {
                        warnings.push(item);
                    }
                }
                _ => {}
            }
        }
        let geometry = self.broken_geometry(&known);
        n_err += geometry.len();
        for v in geometry.iter().take(cap.saturating_sub(errors.len())) {
            errors.push(self.geometry_finding(v));
        }
        let s = report.summary();
        Ok(json!({
            "conformant": s.is_conformant() && geometry.is_empty(),
            "summary": if geometry.is_empty() { s.to_string() } else { format!("{s}; {} broken rules of geometry", geometry.len()) },
            "counts": {"errors": s.errors + geometry.len(), "evaluation_errors": s.evaluation_errors,
                       "warnings": s.warnings, "indeterminate": s.indeterminate,
                       "unsupported": s.unsupported},
            "truncated": report.is_truncated(),
            "errors": errors,
            "warnings": warnings,
            "listed": {"errors": n_err.min(cap), "warnings": n_warn.min(cap),
                       "cap_per_list": cap},
        }))
    }

    // ---------------------------------------------------------------- meshes

    /// `x, y, z` of vertex `v` of `mesh` in world metres.
    fn world(mesh: &ifc_built::BodyMesh, v: usize) -> [f64; 3] {
        let (x, y, z) = (
            mesh.positions[3 * v] as f64,
            mesh.positions[3 * v + 1] as f64,
            mesh.positions[3 * v + 2] as f64,
        );
        let [bx, by, bz] = mesh.world.basis;
        let o = mesh.world.origin;
        [
            bx[0] * x + by[0] * y + bz[0] * z + o[0],
            bx[1] * x + by[1] * y + bz[1] * z + o[1],
            bx[2] * x + by[2] * y + bz[2] * z + o[2],
        ]
    }

    fn mesh_bbox(mesh: &ifc_built::BodyMesh) -> Option<([f64; 3], [f64; 3])> {
        let n = mesh.positions.len() / 3;
        if n == 0 || mesh.indices.is_empty() {
            return None;
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in 0..n {
            let p = Self::world(mesh, v);
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }

    /// Group key for failure reasons: ids and numbers replaced so that
    /// "#307 could not be compiled" and "#9538 could not be compiled" count together.
    fn reason_key(msg: &str) -> String {
        let mut out = String::with_capacity(msg.len());
        let mut in_num = false;
        for ch in msg.chars() {
            if ch.is_ascii_digit() {
                if !in_num {
                    out.push('N');
                    in_num = true;
                }
            } else {
                in_num = false;
                out.push(ch);
            }
        }
        out.replace("#N ", "").replace("#N", "")
    }

    /// `units_report`: the project length unit and the real size of the model in metres, with the same verdicts as
    /// `mesh_report` (`suspect_units`, `model_broken`) plus `no_geometry` and `ok`.
    fn op_units_report(&self) -> Value {
        let unit = self.length_unit();
        let rep = self.op_mesh_report(&json!({"detail": "problems"}));
        let bbox = rep["bbox_m"].clone();
        let extent = if bbox.is_null() {
            Value::Null
        } else {
            let g = |k: &str, i: usize| bbox[k][i].as_f64().unwrap_or(0.0);
            json!([g("max", 0) - g("min", 0), g("max", 1) - g("min", 1), g("max", 2) - g("min", 2)])
        };
        let verdict = match rep.get("verdict").and_then(|v| v.as_str()) {
            Some(v) => v.to_string(),
            None if bbox.is_null() => "no_geometry".to_string(),
            None => "ok".to_string(),
        };
        let hint = match verdict.as_str() {
            "suspect_units" => "the model is smaller than 1 m on every axis or larger than 10 km on one: the length unit of the file is probably wrong",
            "model_broken" => "more than 5 % of the products failed to mesh: the geometry of the file is damaged",
            "no_geometry" => "the file has no product geometry",
            _ => "",
        };
        json!({
            "length_unit": unit.map(|(name, k)| json!({"name": name, "to_metre": k})),
            "bbox_m": bbox,
            "extent_m": extent,
            "totals": rep["totals"],
            "verdict": verdict,
            "hint": hint,
        })
    }

    fn op_mesh_report(&self, req: &Value) -> Value {
        let all = req.get("detail").and_then(|x| x.as_str()) != Some("problems");
        let ifc_built::Meshes { run, ms } = self.meshes();
        let (mut ok, mut empty, mut failed, mut triangles) = (0usize, 0usize, 0usize, 0usize);
        let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut products = Vec::new();
        for (id, r) in run {
            let mut item = self.ident(*id);
            match &**r {
                Ok(m) if m.indices.is_empty() => {
                    empty += 1;
                    item["status"] = json!("empty");
                    if all {
                        products.push(item);
                    }
                }
                Ok(m) => {
                    ok += 1;
                    let t = m.indices.len() / 3;
                    triangles += t;
                    if let Some((a, b)) = Self::mesh_bbox(m) {
                        for k in 0..3 {
                            lo[k] = lo[k].min(a[k]);
                            hi[k] = hi[k].max(b[k]);
                        }
                    }
                    item["status"] = json!("ok");
                    item["triangles"] = json!(t);
                    if all {
                        products.push(item);
                    }
                }
                Err(e) => {
                    failed += 1;
                    let msg = e.to_string();
                    *reasons.entry(Self::reason_key(&msg)).or_insert(0) += 1;
                    item["status"] = json!("failed");
                    item["reason"] = json!(msg);
                    products.push(item);
                }
            }
        }
        let bbox = (ok > 0 && lo[0].is_finite()).then(|| json!({"min": lo, "max": hi}));
        let verdict = verdict_for(ok, failed, lo, hi);
        let mut out = json!({
            "totals": {"products": run.len(), "ok": ok, "empty": empty, "failed": failed,
                       "triangles": triangles},
            "bbox_m": bbox,
            "failures_by_reason": reasons,
            "mesh_ms": ms,
            "products": products,
        });
        if let Some(v) = verdict {
            out["verdict"] = json!(v);
        }
        out
    }

    /// Counts and verdict of the mesh run (what `mesh_report` says, for `view`).
    fn mesh_health(&self) -> Health {
        let run = &self.meshes().run;
        let (mut ok, mut empty, mut failed) = (0usize, 0usize, 0usize);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (_, r) in run {
            match &**r {
                Ok(m) if m.indices.is_empty() => empty += 1,
                Ok(m) => {
                    ok += 1;
                    if let Some((a, b)) = Self::mesh_bbox(m) {
                        for k in 0..3 {
                            lo[k] = lo[k].min(a[k]);
                            hi[k] = hi[k].max(b[k]);
                        }
                    }
                }
                Err(_) => failed += 1,
            }
        }
        Health { verdict: verdict_for(ok, failed, lo, hi), ok, failed, empty }
    }

    // ----------------------------------------------------------------- scene

    fn op_scene(&self) -> Value {
        let run = &self.meshes().run;
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut unsupported: BTreeMap<String, usize> = BTreeMap::new();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut elements = Vec::new();
        for (id, r) in run {
            let class = self
                .model
                .get(*id)
                .map(|e| self.class_name(&e.type_name))
                .unwrap_or_default();
            *counts.entry(class).or_insert(0) += 1;
            let mut item = self.ident(*id);
            item["storey"] = self
                .storey_of(*id)
                .and_then(|s| self.name_of(s))
                .map(Value::from)
                .unwrap_or(Value::Null);
            match &**r {
                Ok(m) => {
                    let bb = Self::mesh_bbox(m);
                    if let Some((a, b)) = bb {
                        for k in 0..3 {
                            lo[k] = lo[k].min(a[k]);
                            hi[k] = hi[k].max(b[k]);
                        }
                    }
                    item["bbox"] = bb
                        .map(|(a, b)| json!([a[0], a[1], a[2], b[0], b[1], b[2]]))
                        .unwrap_or(Value::Null);
                    item["color"] = m.rgba
                        .map(|c| {
                            let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
                            json!((b(c[0]) << 16) | (b(c[1]) << 8) | b(c[2]))
                        })
                        .unwrap_or(Value::Null);
                }
                Err(e) => {
                    *unsupported.entry(Self::reason_key(&e.to_string())).or_insert(0) += 1;
                    item["bbox"] = Value::Null;
                    item["color"] = Value::Null;
                    item["error"] = json!(e.to_string());
                }
            }
            elements.push(item);
        }
        let bounds = if lo[0].is_finite() {
            json!([lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]])
        } else {
            json!([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        };
        json!({
            "format": "ifc",
            "prims": [],
            "layers": [],
            "counts": counts,
            "unsupported": unsupported,
            "units": "m",
            "bounds": bounds,
            "declared_bounds": null,
            "truncated": false,
            "elements": elements,
        })
    }

    // ------------------------------------------------------------------- glb

    fn build_glb_op(&self, req: &Value) -> Result<GlbOut, ApiErr> {
        let up_z = match req.get("up").and_then(|x| x.as_str()) {
            None | Some("y") => false,
            Some("z") => true,
            Some(other) => {
                return Err(err("bad_args", format!("up must be \"y\" or \"z\", not {other:?}")))
            }
        };
        let wanted: Option<HashSet<EntityId>> = match req.get("guids") {
            None | Some(Value::Null) => None,
            Some(Value::Array(list)) => {
                let mut set = HashSet::new();
                for g in list {
                    let text = g
                        .as_str()
                        .ok_or_else(|| err("bad_args", "guids must be strings"))?;
                    set.insert(self.resolve(&json!({"guid": text}))?);
                }
                Some(set)
            }
            Some(_) => return Err(err("bad_args", "guids must be an array")),
        };
        let run = &self.meshes().run;
        let mut nodes: Vec<GlbNode<'_>> = Vec::new();
        for (id, r) in run {
            if wanted.as_ref().is_some_and(|w| !w.contains(id)) {
                continue;
            }
            let Ok(m) = &**r else { continue };
            if m.indices.is_empty() {
                continue; // e.g. IfcAnnotation: placed, but no triangles
            }
            let ident = self.ident(*id);
            let guid = ident["guid"].as_str().map(str::to_string);
            let mut extras = json!({
                "id": id.0, "class": ident["class"], "name": ident["name"],
                "storey": self.storey_of(*id).and_then(|s| self.name_of(s)),
            });
            if let Some(map) = extras.as_object_mut() {
                map.retain(|_, v| !v.is_null());
            }
            nodes.push(GlbNode {
                name: guid.unwrap_or_else(|| format!("#{}", id.0)),
                extras,
                matrix: ifc::column_major(&m.world),
                positions: &m.positions,
                indices: &m.indices,
                rgba: m.rgba,
            });
        }
        Ok(build_glb(&nodes, up_z))
    }

    // ------------------------------------------------------------------ save

    fn op_save(&self, req: &Value) -> Result<Value, ApiErr> {
        let path = req
            .get("path")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("bad_args", "need \"path\" (string)"))?;
        let bytes = ifc::StepCodec
            .write_bytes(&self.model)
            .map_err(|e| err("io", format!("ifc write: {e}")))?;
        std::fs::write(path, packed(path, &bytes)).map_err(|e| err("io", format!("write {path}: {e}")))?;
        // Trace losses (spec 6.4): read the bytes back and compare per class.
        let back = ifc::StepCodec
            .read_bytes(&bytes)
            .map_err(|e| err("io", format!("the written file does not read back: {e}")))?;
        let before: HashMap<&str, usize> = self.model.type_histogram().into_iter().collect();
        let after: HashMap<&str, usize> = back.type_histogram().into_iter().collect();
        let mut diff: Vec<Value> = Vec::new();
        let mut names: Vec<&&str> = before.keys().chain(after.keys()).collect();
        names.sort();
        names.dedup();
        for name in names {
            let (b, a) = (before.get(*name).copied().unwrap_or(0), after.get(*name).copied().unwrap_or(0));
            if a != b {
                diff.push(json!({"class": self.class_name(name), "before": b, "after": a}));
            }
        }
        Ok(json!({
            "saved": path,
            "bytes": bytes.len(),
            "entities_before": self.model.len(),
            "entities_after": back.len(),
            "lost": diff,
        }))
    }
}

/// Spec 6.4: more than 5 % failed products means the model itself is broken;
/// a model smaller than 1 m or larger than 10 km on every axis is a units mistake.
fn verdict_for(ok: usize, failed: usize, lo: [f64; 3], hi: [f64; 3]) -> Option<&'static str> {
    if ok + failed > 0 && (failed as f64) / ((ok + failed) as f64) > 0.05 {
        return Some("model_broken");
    }
    if ok > 0 && lo[0].is_finite() {
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        if ext.iter().all(|e| *e < 1.0) || ext.iter().any(|e| *e > 10_000.0) {
            return Some("suspect_units");
        }
    }
    None
}

impl ViewSource for IfcDoc {
    fn scene(&self) -> &RenderScene {
        self.render_scene()
    }

    fn unit_label(&self) -> Option<String> {
        Some("m".to_string())
    }

    fn axes(&self) -> Vec<view::Axis> {
        ifc_axes::axes_of(&self.model, self.schema)
    }

    fn scene_for(&self, cut_openings: bool) -> (&RenderScene, view::OpeningsInfo) {
        if cut_openings {
            if let Some(n) = self.render_scene_net() {
                return (&n.scene, view::OpeningsInfo { cut: n.cut, fallback: n.kept_whole, ms: n.ms, applied: true });
            }
        }
        (self.render_scene(), view::OpeningsInfo::default())
    }

    fn storeys(&self) -> Vec<Storey> {
        self.storey_list()
            .into_iter()
            .map(|(elevation_m, id)| Storey {
                name: self.name_of(id).unwrap_or_else(|| format!("#{}", id.0)),
                elevation_m,
            })
            .collect()
    }

    fn health(&self) -> Option<Health> {
        Some(self.mesh_health())
    }

    fn select_draws(&self, selector: &str) -> Result<Vec<usize>, ApiErr> {
        let sel = Selector::parse(selector).map_err(|e| err("bad_args", format!("selector: {e}")))?;
        let hit: HashSet<u64> = SelectorIndex::new(&self.model, self.schema)
            .select(&sel)
            .map_err(|e| err("bad_args", format!("selector: {e}")))?
            .into_iter()
            .map(|id| id.0)
            .collect();
        Ok(self
            .render_scene()
            .infos
            .iter()
            .enumerate()
            .filter(|(_, info)| hit.contains(&info.entity))
            .map(|(i, _)| i)
            .collect())
    }

    fn numbers(&self, of: &str, measure: bool) -> Result<view::Numbers, ApiErr> {
        self.look_numbers(of, measure)
    }

    fn color_options(&self) -> Result<Value, ApiErr> {
        Ok(self.look_options())
    }

    fn rebar_rows(&self, of: &str) -> Result<(Vec<String>, Vec<Option<usize>>), ApiErr> {
        self.look_rebar(of)
    }

    fn pour_rows(&self) -> Result<(Vec<String>, Vec<Option<usize>>), ApiErr> {
        self.look_pours()
    }

    fn groups(&self) -> view::Groups {
        self.look_groups().unwrap_or_default()
    }

    fn property_texts(&self, path: &str) -> Result<Vec<Option<String>>, ApiErr> {
        if path.starts_with("*.") {
            return Ok(self.look_texts(path).unwrap_or_else(|| vec![None; self.render_scene().infos.len()]));
        }
        let path = match ifc::selector::ValuePath::parse(path) {
            Ok(p) => p,
            Err(e) => return self.look_texts(path).ok_or_else(|| err("bad_args", format!("property path {path:?}: {e}"))),
        };
        let index = SelectorIndex::new(&self.model, self.schema);
        Ok(self
            .render_scene()
            .infos
            .iter()
            .map(|info| {
                let v = index.value(EntityId(info.entity), &path).ok()?;
                let t = ifc::selector::value_text(&v, "");
                (!t.is_empty()).then_some(t)
            })
            .collect())
    }
}
