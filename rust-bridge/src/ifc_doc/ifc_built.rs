// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What is built from the model to be drawn (the body of every product, the scenes made of them), and how it is kept
//! across an edit: only the products that the edit reaches are built again.
//!
//! An edit names the entities it wrote ([`ifc::Inverse::summary`]), and those are rarely the product itself: a move
//! writes a new `IfcAxis2Placement3D`, a colour an `IfcStyledItem`, a thickness an `IfcMaterialLayer`. [`Change`]
//! follows the references back from what was written to the products whose body, colour or layers depend on it. It
//! looks twice, at the model before the edit and at the one after it: what an element has lost (an opening taken out of
//! a wall, a style taken off an item) can only be seen in the first.
//!
//! Whatever is written that this file has no word for is followed as any other reference: at worst a product is built
//! again without need. What touches everything (units, contexts, the project) builds the whole model anew.
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use ifc::geometry::Transform;
use ifc::spatial::SpatialTree;
use ifc::{EntityId, Model, Schema};

use super::{ifc_bar, ifc_edit, ifc_walls, IfcDoc};
use crate::render_scene::{Draw, Info, RenderScene, SceneKind};

pub(super) type Body = Arc<ifc::geometry::GeometryResult<BodyMesh>>;

/// The body of a product as triangles, in metres in the frame of its placement.
pub(super) struct BodyMesh {
    pub world: Transform,
    /// `x, y, z` of every vertex.
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    /// The colour that the file gives it; the last number is 1 for what cannot be seen through.
    pub rgba: Option<[f32; 4]>,
    /// A closed body, not a surface.
    pub solid: bool,
    /// Its vertices are rings of so many points round the axes of bars ([`ifc_bar::tube`]); 0: any other body.
    pub sides: u8,
}

type Coloured<E> = Result<Option<ifc::SurfaceColour>, E>;

fn rgba_of<E>(c: &Coloured<E>) -> Option<[f32; 4]> {
    let c = c.as_ref().ok()?.as_ref()?;
    Some([c.rgb[0] as f32, c.rgb[1] as f32, c.rgb[2] as f32, 1.0 - c.transparency.unwrap_or(0.0).clamp(0.0, 1.0) as f32])
}

impl From<ifc::ProductMesh> for BodyMesh {
    fn from(m: ifc::ProductMesh) -> BodyMesh {
        let solid = m.closure == ifc::geometry::compile::MeshClosure::Solid;
        BodyMesh { world: m.world, positions: m.positions, indices: m.indices, rgba: rgba_of(&m.colour), solid, sides: 0 }
    }
}

/// The body of every product that has a shape, in the order of the ids.
#[derive(Clone)]
pub(super) struct Meshes {
    pub run: Vec<(EntityId, Body)>,
    /// How long the last building took.
    pub ms: u128,
}

/// The scene with doors and windows cut out of their hosts.
pub(super) struct NetScene {
    pub scene: RenderScene,
    /// The hosts that were cut, and those that the library could not cut (they stay whole).
    pub cut: usize,
    pub kept_whole: usize,
    pub ms: u128,
    /// Every host by its id: its body with the openings cut out; `None`: it could not be cut.
    hosts: HashMap<u64, Option<Arc<Draw>>>,
}

/// What was built of the model as it was before its last edits.
#[derive(Clone)]
pub(super) struct Built {
    meshes: Arc<Meshes>,
    render: Option<Arc<RenderScene>>,
    net: Option<Arc<NetScene>>,
    /// The products that these edits reached: of them nothing here is true any more.
    stale: BTreeSet<EntityId>,
}

/// What an edit reached.
#[derive(Default)]
pub(crate) struct Change {
    products: BTreeSet<EntityId>,
    /// Everything has to be built again.
    all: bool,
    /// The storeys, or what stands on them.
    tree: bool,
    /// Properties, quantities, types.
    props: bool,
    /// The relations that the edit only writes to, as they were: what they join, and to what.
    joined: HashMap<EntityId, (BTreeSet<EntityId>, Option<EntityId>)>,
}

/// What an entity is to the bodies of the products.
enum Role {
    Product,
    /// Its occurrences share its body and its material.
    Type,
    /// Points at what it says something about, by these attributes; with `up` it is also a part of something.
    About { slots: &'static [usize], up: bool },
    /// Units, contexts, the project: everything depends on it.
    Everything,
    /// Says nothing about a body.
    Nothing,
    /// A part of a body, a placement, a style or a material: whatever refers to it depends on it.
    Part,
}

fn role(schema: &Schema, t: &str) -> Role {
    match t {
        "IFCPROJECT" | "IFCUNITASSIGNMENT" | "IFCSIUNIT" | "IFCCONVERSIONBASEDUNIT" | "IFCCONVERSIONBASEDUNITWITHOFFSET"
        | "IFCDERIVEDUNIT" | "IFCDIMENSIONALEXPONENTS" | "IFCMEASUREWITHUNIT" | "IFCREPRESENTATIONCONTEXT"
        | "IFCGEOMETRICREPRESENTATIONCONTEXT" | "IFCGEOMETRICREPRESENTATIONSUBCONTEXT" => return Role::Everything,
        // the wall and its opening, the body and what is added to it; RelatedObjects of the two others
        "IFCRELVOIDSELEMENT" | "IFCRELPROJECTSELEMENT" => return Role::About { slots: &[4, 5], up: false },
        "IFCRELDEFINESBYTYPE" | "IFCRELASSOCIATESMATERIAL" => return Role::About { slots: &[4], up: false },
        "IFCSTYLEDITEM" | "IFCINDEXEDCOLOURMAP" => return Role::About { slots: &[0], up: true },
        "IFCPRESENTATIONLAYERASSIGNMENT" | "IFCPRESENTATIONLAYERWITHSTYLE" => return Role::About { slots: &[2], up: false },
        "IFCMATERIALDEFINITIONREPRESENTATION" => return Role::About { slots: &[3], up: false },
        "IFCSHAPEASPECT" => return Role::About { slots: &[4], up: false },
        "IFCOWNERHISTORY" | "IFCPERSON" | "IFCORGANIZATION" | "IFCPERSONANDORGANIZATION" | "IFCAPPLICATION" => return Role::Nothing,
        _ => {}
    }
    let is = |class: &str| schema.is_a(t, class);
    if is("IfcProduct") {
        Role::Product
    } else if is("IfcTypeObject") {
        Role::Type
    } else if is("IfcRoot") || is("IfcProperty") || is("IfcPhysicalQuantity") {
        Role::Nothing
    } else {
        Role::Part
    }
}

/// The body, the placement or the look of something, and nothing that a tree of storeys or a list of properties is
/// made of.
fn only_shape(schema: &Schema, t: &str) -> bool {
    ["IfcRepresentationItem", "IfcObjectPlacement", "IfcRepresentation", "IfcProductRepresentation", "IfcRepresentationMap", "IfcProfileDef"]
        .iter()
        .any(|c| schema.is_a(t, c))
}

/// The members of a list and what it gives them: `RelatedObjects` and the type or the material.
fn joins(e: &ifc::Entity) -> (BTreeSet<EntityId>, Option<EntityId>) {
    let mut of = BTreeSet::new();
    if let Some(v) = e.attributes.get(4) {
        v.for_each_ref(&mut |x| {
            of.insert(x);
        });
    }
    (of, e.reference(5))
}

impl Change {
    /// What the entities `written` by an edit reach in the model as it was before it. Not needed for an edit that only
    /// created entities.
    pub(crate) fn see_before(&mut self, m: &Model, schema: &Schema, written: &ifc::Restored) {
        let mut todo = self.look(m, schema, written);
        todo.retain(|id| {
            let list = m.get(*id).filter(|e| written.modified.contains(id) && matches!(&*e.type_name, "IFCRELDEFINESBYTYPE" | "IFCRELASSOCIATESMATERIAL"));
            if let Some(e) = list {
                self.joined.insert(*id, joins(e));
            }
            list.is_none()
        });
        self.reach(m, schema, todo);
    }

    /// The same in the model after it.
    pub(crate) fn see_after(&mut self, m: &Model, schema: &Schema, written: &ifc::Restored) {
        let mut todo = self.look(m, schema, written);
        // one more element of a type, or of a material: the others that have it stay as they are
        let mut some: Vec<EntityId> = Vec::new();
        todo.retain(|id| {
            let (Some((was, by)), Some(e)) = (self.joined.get(id), m.get(*id)) else { return true };
            let (now, by_now) = joins(e);
            if *by != by_now {
                return true;
            }
            some.extend(was.symmetric_difference(&now));
            false
        });
        todo.extend(some);
        self.reach(m, schema, todo);
    }

    fn look(&mut self, m: &Model, schema: &Schema, written: &ifc::Restored) -> Vec<EntityId> {
        let new_or_gone = written.created.iter().chain(&written.removed).map(|id| (*id, false));
        let mut ids = Vec::new();
        for (id, stays) in new_or_gone.chain(written.modified.iter().map(|id| (*id, true))) {
            let Some(e) = m.get(id) else { continue };
            ids.push(id);
            // an element that is only written to (its placement, its name) stands where it stood in the tree
            let element = stays && schema.is_a(&e.type_name, "IfcElement");
            if !element && !only_shape(schema, &e.type_name) {
                self.tree |= schema.is_a(&e.type_name, "IfcRoot");
                self.props = true;
            }
        }
        ids
    }

    fn reach(&mut self, m: &Model, schema: &Schema, mut todo: Vec<EntityId>) {
        if self.all || todo.is_empty() {
            return;
        }
        let back = m.reverse_index();
        let mut seen: HashSet<EntityId> = HashSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(e) = m.get(id) else { continue };
            let up = match role(schema, &e.type_name) {
                Role::Nothing => false,
                Role::Everything => {
                    self.all = true;
                    return;
                }
                Role::Product => {
                    self.products.insert(id);
                    // an opening is a hole in its host, and an addition a part of it
                    for r in back.referrers(id).iter().filter(|r| r.slot == 5) {
                        if m.get(r.from).is_some_and(|x| matches!(&*x.type_name, "IFCRELVOIDSELEMENT" | "IFCRELPROJECTSELEMENT")) {
                            todo.push(r.from);
                        }
                    }
                    false
                }
                Role::Type => {
                    let of_type = |r: &&ifc::Referrer| r.slot == 5 && m.get(r.from).is_some_and(|x| x.is_type("IFCRELDEFINESBYTYPE"));
                    todo.extend(back.referrers(id).iter().filter(of_type).map(|r| r.from));
                    false
                }
                Role::About { slots, up } => {
                    for s in slots {
                        if let Some(v) = e.attributes.get(*s) {
                            v.for_each_ref(&mut |x| todo.push(x));
                        }
                    }
                    up
                }
                Role::Part => true,
            };
            if up {
                // a layer of the presentation names the items that are on it: it is not made of them
                let on_layer = |r: &&ifc::Referrer| r.slot == 2 && m.get(r.from).is_some_and(|x| x.type_name.starts_with("IFCPRESENTATIONLAYER"));
                todo.extend(back.referrers(id).iter().filter(|r| !on_layer(r)).map(|r| r.from));
            }
        }
    }
}

/// Whether the library would build a body of `id` (what `geometric_products` asks of every entity).
fn has_shape(m: &Model, id: EntityId) -> bool {
    let shape = m.get(id).and_then(|e| e.attributes.get(6)).and_then(|v| v.as_ref_id()).and_then(|s| m.get(s));
    shape.is_some_and(|s| s.type_name.contains("PRODUCTREPRESENTATION") || s.type_name.contains("PRODUCTDEFINITIONSHAPE"))
}

impl Built {
    fn draw_of<'a>(&self, scene: &'a RenderScene) -> HashMap<u64, &'a Arc<Draw>> {
        let still = |i: &Info| !self.stale.contains(&EntityId(i.entity));
        scene.infos.iter().zip(&scene.draws).filter(|(i, _)| still(i)).map(|(i, d)| (i.entity, d)).collect()
    }
}

impl IfcDoc {
    pub(super) fn meshes(&self) -> &Meshes {
        self.meshes.get_or_init(|| {
            let t = Instant::now();
            let run = match &self.built {
                Some(b) => self.meshes_after(b),
                None => self.bodies_of(ifc::geometry::geometric_products(&self.model)),
            };
            Arc::new(Meshes { run, ms: t.elapsed().as_millis() })
        })
    }

    /// The bodies of these products, in the order of the ids: bars as tubes of our own, the rest from the library.
    fn bodies_of(&self, ids: Vec<EntityId>) -> Vec<(EntityId, Body)> {
        let units = ifc::geometry::units::resolve(&self.model).ok();
        let mut steel: Vec<(EntityId, Vec<ifc_bar::Bar>)> = Vec::new();
        let mut rest = Vec::with_capacity(ids.len());
        let mut bars = units.as_ref().map(|u| ifc_bar::Bars::new(&self.model, self.schema, u));
        for id in ids {
            let is_bar = ifc_edit::is_a(&self.model, self.schema, id, "IfcReinforcingElement");
            match bars.as_mut().filter(|_| is_bar).and_then(|b| b.of(id)) {
                Some(b) => steel.push((id, b)),
                None => rest.push(id),
            }
        }
        let library = if rest.is_empty() { Vec::new() } else { ifc::product_meshes(&self.model, Some(&rest)) };
        let mut run: Vec<(EntityId, Body)> = library.into_iter().map(|(id, r)| (id, Arc::new(r.map(BodyMesh::from)))).collect();
        if let Some(units) = units.filter(|_| !steel.is_empty()) {
            let detail = ifc_bar::Detail::of(self.model.ids_of_type("IFCREINFORCINGBAR").len());
            let colours = ifc::ColourResolver::new(&self.model).ok();
            let places = ifc::geometry::products_world_transforms(&self.model, &units, steel.iter().map(|s| s.0));
            run.extend(steel.iter().zip(places).map(|((id, bars), (_, world))| {
                let body = world.map(|world| {
                    let sides = bars.iter().map(|b| detail.sides(b.radius)).max().unwrap_or(6);
                    let (mut positions, mut indices) = (Vec::new(), Vec::new());
                    bars.iter().for_each(|b| ifc_bar::tube(b, sides, detail, &mut positions, &mut indices));
                    let rgba = colours.as_ref().and_then(|c| rgba_of(&c.product_colour(*id)));
                    BodyMesh { world, positions, indices, rgba, solid: true, sides: sides as u8 }
                });
                (*id, Arc::new(body))
            }));
            run.sort_by_key(|x| x.0);
        }
        run
    }

    /// The bodies of the model as it is now: those of the last building, and the ones that went stale built anew.
    fn meshes_after(&self, b: &Built) -> Vec<(EntityId, Body)> {
        let ids: Vec<EntityId> = b.stale.iter().copied().filter(|id| has_shape(&self.model, *id)).collect();
        let kept = b.meshes.run.iter().filter(|(id, _)| !b.stale.contains(id)).cloned();
        let mut run: Vec<(EntityId, Body)> = kept.chain(self.bodies_of(ids)).collect();
        run.sort_by_key(|x| x.0);
        run
    }

    /// Every product mesh as a `Draw` (placement kept apart from the local
    /// vertices), with the names the view filters and labels by.
    pub(super) fn render_scene(&self) -> &RenderScene {
        self.render.get_or_init(|| {
            let known = self.built.as_ref().and_then(|b| b.render.as_ref().map(|r| b.draw_of(r))).unwrap_or_default();
            let mut draws: Vec<Arc<Draw>> = Vec::new();
            let mut infos = Vec::new();
            for (id, r) in &self.meshes().run {
                let Ok(m) = &**r else { continue };
                if m.indices.is_empty() {
                    continue;
                }
                draws.push(known.get(&id.0).map(|d| Arc::clone(d)).unwrap_or_else(|| Arc::new(self.draw_of(*id, m))));
                infos.push(self.info_of(*id));
            }
            Arc::new(RenderScene::new(SceneKind::Ifc, draws, infos))
        })
    }

    fn draw_of(&self, id: EntityId, m: &BodyMesh) -> Draw {
        let mut d = Draw::new(
            m.rgba,
            m.solid,
            m.world.basis,
            m.world.origin,
            m.positions.clone(),
            m.indices.clone(),
            Vec::new(),
        );
        d.sides = m.sides;
        // C14.2: the layers of a wall of SikkatuCAD as bands of its cut face
        if ifc_edit::is_a(&self.model, self.schema, id, "IfcWall") {
            d.bands = ifc_walls::bands_of(&self.model, self.schema, id, m.world.basis, m.world.origin, &m.positions);
        }
        d
    }

    fn info_of(&self, id: EntityId) -> Info {
        let who = ifc::root_identity(&self.model, self.schema, id);
        let class = self.model.get(id).map(|e| self.class_name(&e.type_name)).unwrap_or_default();
        Info {
            guid: who.and_then(|w| w.global_id).map(str::to_string).unwrap_or_else(|| format!("#{}", id.0)),
            name: who.and_then(|w| w.name).map(str::to_string),
            storey: self.storey_of(id).and_then(|s| self.name_of(s)),
            layer: None,
            entity: id.0,
            // a construction joint is no thing either, and somebody has to see where it is
            unseen: crate::view::is_no_thing(&class) && !super::ifc_joint::is_joint(&self.model, self.schema, id),
            class,
        }
    }

    /// Hosts of at least one `IfcRelVoidsElement` (walls and slabs with openings).
    fn voided_hosts(&self) -> HashSet<EntityId> {
        self.model
            .ids_of_type("IFCRELVOIDSELEMENT")
            .iter()
            .filter_map(|rel| {
                let v = ifc::attribute_by_name(&self.model, self.schema, *rel, "RelatingBuildingElement")
                    .ok()
                    .flatten()?;
                match v.unwrap_typed() {
                    ifc::Value::Ref(id) => Some(*id),
                    _ => None,
                }
            })
            .collect()
    }

    /// `None` when no element of the model has an opening. Otherwise the
    /// scene whose hosts are net bodies; a host the library cannot cut stays
    /// gross and is counted.
    pub(super) fn render_scene_net(&self) -> Option<&NetScene> {
        let voided = self.voided_hosts();
        if voided.is_empty() {
            return None;
        }
        Some(self.render_net.get_or_init(|| {
            let t = Instant::now();
            let gross = self.render_scene();
            let known = self.built.as_ref().and_then(|b| b.net.as_ref().map(|n| (&n.hosts, &b.stale)));
            let mut hosts: HashMap<u64, Option<Arc<Draw>>> = HashMap::new();
            let mut draws = Vec::with_capacity(gross.draws.len());
            for (d, info) in gross.draws.iter().zip(&gross.infos) {
                let id = EntityId(info.entity);
                if !voided.contains(&id) {
                    draws.push(Arc::clone(d));
                    continue;
                }
                let before = known.filter(|(_, stale)| !stale.contains(&id)).and_then(|(h, _)| h.get(&id.0).cloned());
                let net = before.unwrap_or_else(|| self.cut_body(id, d).map(Arc::new));
                draws.push(net.as_ref().map_or_else(|| Arc::clone(d), Arc::clone));
                hosts.insert(id.0, net);
            }
            let cut = hosts.values().filter(|n| n.is_some()).count();
            let scene = RenderScene::new(SceneKind::Ifc, draws, gross.infos.clone());
            Arc::new(NetScene { scene, cut, kept_whole: hosts.len() - cut, ms: t.elapsed().as_millis(), hosts })
        }))
    }

    /// The body of the host `id` with its openings cut out; `whole` is the one without.
    fn cut_body(&self, id: EntityId, whole: &Draw) -> Option<Draw> {
        let tolerance = ifc::geometry::compile::Tolerance::MILLIMETRE;
        let net = ifc::geometry::compile::compile_product_mesh_net(&self.model, id, tolerance).ok().flatten()?;
        if net.mesh.indices.is_empty() {
            return None;
        }
        // World metres: rebase on the box centre so f32 stays exact.
        let mut bb = crate::raster::camera::BBox::EMPTY;
        for p in &net.mesh.positions {
            bb.grow([p.x, p.y, p.z]);
        }
        let c = bb.centre();
        let pos: Vec<f32> = net
            .mesh
            .positions
            .iter()
            .flat_map(|p| [(p.x - c[0]) as f32, (p.y - c[1]) as f32, (p.z - c[2]) as f32])
            .collect();
        let mut d = Draw::new(
            whole.file_rgba,
            net.closure == ifc::geometry::compile::MeshClosure::Solid,
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            c,
            pos,
            net.mesh.indices,
            Vec::new(),
        );
        d.bands = whole.bands.clone();
        Some(d)
    }

    /// The model was written to: what `change` reached is built again when it is asked for next, the rest stays.
    pub(super) fn changed(&mut self, change: Change) {
        if change.tree {
            self.tree = Arc::new(SpatialTree::build(&self.model));
        }
        if change.props {
            self.props = OnceLock::new();
            self.quants = OnceLock::new();
        }
        let built = match self.meshes.take() {
            Some(meshes) => Some(Built { meshes, render: self.render.take(), net: self.render_net.take(), stale: BTreeSet::new() }),
            None => self.built.take(),
        };
        self.render = OnceLock::new();
        self.render_net = OnceLock::new();
        self.steel = OnceLock::new();
        self.site = OnceLock::new();
        self.built = built.filter(|_| !change.all).map(|mut b| {
            b.stale.extend(change.products);
            b
        });
    }

    /// Everything that was built is forgotten: what comes next is built from the model alone.
    #[cfg(test)]
    pub(crate) fn forget_built(&mut self) {
        self.tree = Arc::new(SpatialTree::build(&self.model));
        self.props = OnceLock::new();
        self.quants = OnceLock::new();
        self.meshes = OnceLock::new();
        self.render = OnceLock::new();
        self.render_net = OnceLock::new();
        self.steel = OnceLock::new();
        self.site = OnceLock::new();
        self.built = None;
    }

    /// The products of the last building that the edits since then have reached (`None`: nothing is kept).
    #[cfg(test)]
    pub(crate) fn stale(&self) -> Option<usize> {
        self.built.as_ref().map(|b| b.stale.len())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::edit::run_in;
    use crate::sessions::{Doc, Session};

    fn house() -> Session {
        crate::read_session(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sikkatu-house-b.ifc")).expect("the house opens")
    }

    fn model(s: &mut Session) -> &mut IfcDoc {
        match &mut s.doc {
            Doc::Ifc(d) => Arc::make_mut(d),
            Doc::Cad(_) => panic!("a model"),
        }
    }

    fn warm(d: &IfcDoc) {
        d.render_scene();
        d.render_scene_net();
        d.props.get_or_init(|| Arc::new(ifc::properties::resolved_properties(&d.model).0));
        d.quants.get_or_init(|| Arc::new(ifc::properties::resolved_quantities(&d.model).0));
    }

    /// Everything that is built from the model, taken over from before where the edits did not reach, is what a building
    /// from nothing gives.
    fn as_from_nothing(s: &mut Session, after: &str) {
        let doc = model(s);
        let mut anew = doc.clone();
        anew.forget_built();
        warm(doc);
        warm(&anew);
        let same_scene = |a: &RenderScene, b: &RenderScene, what: &str| {
            assert_eq!(a.draws.len(), b.draws.len(), "{what} after {after}");
            for ((d, i), (e, j)) in a.draws.iter().zip(&a.infos).zip(b.draws.iter().zip(&b.infos)) {
                assert_eq!(format!("{i:?}"), format!("{j:?}"), "{what} after {after}");
                assert_eq!(format!("{d:?}"), format!("{e:?}"), "{what} of {} {} after {after}", i.class, i.guid);
            }
        };
        same_scene(doc.render_scene(), anew.render_scene(), "the scene");
        let (a, b) = (doc.render_scene_net().expect("openings"), anew.render_scene_net().expect("openings"));
        assert_eq!((a.cut, a.kept_whole), (b.cut, b.kept_whole), "after {after}");
        same_scene(&a.scene, &b.scene, "the scene with openings");
        assert_eq!(format!("{:?}", doc.tree), format!("{:?}", anew.tree), "after {after}");
        assert_eq!(doc.props.get(), anew.props.get(), "after {after}");
        assert_eq!(doc.quants.get(), anew.quants.get(), "after {after}");
    }

    fn all_of(d: &IfcDoc, class: &str) -> Vec<String> {
        let ids = super::super::ifc_penetration::ids_of(&d.model, d.schema, class);
        ids.into_iter().filter_map(|id| d.guid_of(id)).collect()
    }

    #[test]
    fn what_an_edit_does_not_reach_is_taken_over_and_the_rest_is_right() {
        let mut s = house();
        warm(model(&mut s));
        let (walls, doors, windows, slabs) = {
            let d = model(&mut s);
            (all_of(d, "IfcWall"), all_of(d, "IfcDoor"), all_of(d, "IfcWindow"), all_of(d, "IfcSlab"))
        };
        let voided = {
            let d = model(&mut s);
            let hosts = d.voided_hosts();
            walls.iter().filter(|g| hosts.iter().any(|h| d.guid_of(*h).as_deref() == Some(g.as_str()))).cloned().collect::<Vec<_>>()
        };
        let one = |target: Option<&String>, action: &str, params: Value| json!({"target": target, "action": action, "params": params});
        let edits = [
            one(Some(&voided[0]), "move", json!({"dx": 0.1})),
            one(Some(&voided[0]), "rotate", json!({"deg": 3.0})),
            one(Some(&voided[1]), "move", json!({"dy": 0.2, "drag_joined": true})),
            one(Some(&voided[0]), "set_attr", json!({"name": "Name", "value": "Another name"})),
            one(Some(&voided[0]), "set_prop", json!({"pset": "Some_Set", "name": "N", "value": "x"})),
            one(Some(&voided[1]), "add_opening", json!({"at": 0.3, "sill": 1.0, "width": 0.2, "height": 0.2})),
            one(Some(&windows[0]), "slide", json!({"along": 0.05})),
            one(Some(&windows[0]), "resize_opening", json!({"width": 0.7, "height": 0.9})),
            one(Some(&windows[1]), "delete", json!({})),
            one(Some(&doors[0]), "delete", json!({})),
            one(Some(&walls[2]), "clone", json!({"dx": 20.0})),
            one(None, "add_wall", json!({"start": [30, 0], "end": [34, 0], "height": 3, "thickness": 0.2})),
            // the wall that was just made: its layers are the colours of its cut
            one(None, "set_wall_layers", json!({"layers": [{"material": "brick", "thickness": 0.12}, {"material": "mineral wool", "thickness": 0.1}, {"material": "gypsum", "thickness": 0.02}]})),
            one(None, "add_storey", json!({"name": "Attic", "elevation": 9.0})),
            one(Some(&slabs[0]), "move", json!({"dz": 0.05})),
            one(Some(&voided[2]), "delete", json!({})),
        ];
        let (mut steps, mut made) = (0, Value::Null);
        for e in &edits {
            let what = e["action"].as_str().unwrap_or_default().to_string();
            let mut req = e.clone();
            req["op"] = json!("edit");
            req["validate"] = json!(false);
            if what == "set_wall_layers" {
                req["target"] = made.clone();
            }
            let reply = run_in(&mut s, "edit", &req).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            made = reply["created"][0].clone();
            steps += 1;
            let (stale, of) = { let d = model(&mut s); (d.stale().expect("the last building is kept"), ifc::geometry::geometric_products(&d.model).len()) };
            assert!(stale * 2 < of, "{what} reached {stale} products of {of}");
            as_from_nothing(&mut s, &what);
        }
        // several edits before anybody asks for the scene
        for e in [&edits[0], &edits[3], &edits[11]] {
            run_in(&mut s, "edit", &json!({"action": e["action"], "target": e["target"], "params": e["params"], "validate": false})).expect("an edit");
            steps += 1;
        }
        as_from_nothing(&mut s, "three edits");
        for op in ["undo", "redo", "undo"] {
            for _ in 0..steps {
                run_in(&mut s, op, &json!({})).expect("a step");
                as_from_nothing(&mut s, op);
            }
        }
    }

    #[test]
    fn a_refused_edit_keeps_what_was_built() {
        let mut s = house();
        warm(model(&mut s));
        let meshes = Arc::as_ptr(model(&mut s).meshes.get().expect("built"));
        let wall = all_of(model(&mut s), "IfcWall").remove(0);
        let batch = json!({"edits": [
            {"action": "move", "target": wall, "params": {"dx": 1.0}},
            {"action": "move", "target": wall, "params": {}},
        ]});
        assert!(run_in(&mut s, "edit_batch", &batch).is_err());
        assert_eq!(model(&mut s).meshes.get().map(Arc::as_ptr), Some(meshes), "nothing has changed: nothing is built again");
        as_from_nothing(&mut s, "a refused batch");
    }
}
