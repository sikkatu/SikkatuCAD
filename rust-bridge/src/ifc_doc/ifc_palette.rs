// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C10: what can be made. Two read operations that need no file:
//!
//! - `palette {lang?}`: the ready elements of `assets/palette.json` by section (building, air conditioning,
//!   ventilation, water, sewerage, sanitary ware, electrical, furniture), each with its icon, its class and the
//!   fields of its form, in English, Russian or Chinese. The screen draws its buttons from it, an agent places them
//!   with `add_preset`.
//! - `classes {schema?, root?, q?}`: every class of a release that `add_element` can make, with its
//!   `PredefinedType` values and its type class.
use std::sync::{OnceLock, RwLock};

use serde_json::{json, Value as J};

use super::ifc_edit::V3;
use super::ifc_mep::{enum_values, parts_size, Part};
use super::ifc_shape::Section;
use super::*;

/// The palette as it is built into the library.
const PALETTE_JSON: &str = include_str!("../../assets/palette.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Placed at a point: boxes and cylinders, maybe ports.
    Point,
    /// Between two points on the floor: a beam on the ground, a railing, a strip footing.
    Linear,
    /// Over an outline: a roof, a floor finish, a ceiling.
    Outline,
    /// A straight stair between two points.
    Stair,
    /// A run of segments and bends through points.
    Run,
    /// Cast into concrete: a plate with anchors, or bolts (`ifc_embed.rs`).
    Embed,
}

/// A port of a preset (or of a request), in the element's frame.
#[derive(Clone, Debug)]
pub(super) struct PortSpec {
    pub name: String,
    pub at: V3,
    pub dir: V3,
    pub flow: String,
    pub kind: String,
    pub system: Option<String>,
    pub diameter: Option<f64>,
}

/// One ready element.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub id: String,
    pub icon: String,
    pub category: String,
    pub label: [String; 5],
    pub label_en: String,
    pub kind: Kind,
    pub class: String,
    pub predefined_type: Option<String>,
    pub object_type: Option<String>,
    pub elevation: f64,
    pub parts: Vec<Part>,
    pub ports: Vec<PortSpec>,
    pub profile: Option<Section>,
    pub fitting: Option<String>,
    pub port_kind: Option<String>,
    pub system: Option<String>,
    pub slope: f64,
    pub width: f64,
    pub height: f64,
    pub base: f64,
    pub thickness: f64,
    pub steps: u64,
    /// C12.13: where it goes by default: `floor`, `wall`, `ceiling` or `top`.
    pub mount: Option<String>,
    /// How an embedded part is made: the parameters of `add_embed`.
    pub embed: J,
}

impl Item {
    /// The ports, their places scaled with the size of the element.
    pub(super) fn scaled_ports(&self, k: V3) -> Vec<PortSpec> {
        self.ports
            .iter()
            .map(|p| PortSpec {
                at: [p.at[0] * k[0], p.at[1] * k[1], p.at[2] * k[2]],
                ..p.clone()
            })
            .collect()
    }
}

pub(super) struct Palette {
    pub raw: J,
    pub items: Vec<Item>,
}

/// A text of the palette in the languages of the app (en, ru, zh, es, th); a missing one is the English.
fn labels(v: &J) -> [String; 5] {
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let en = get("en");
    let or_en = |s: String| if s.is_empty() { en.clone() } else { s };
    [en.clone(), or_en(get("ru")), or_en(get("zh")), or_en(get("es")), or_en(get("th"))]
}

fn v3(v: Option<&J>) -> V3 {
    let a = v.and_then(|x| x.as_array());
    let at = |i: usize| a.and_then(|a| a.get(i)).and_then(|x| x.as_f64()).unwrap_or(0.0);
    [at(0), at(1), at(2)]
}

fn parse(raw: J) -> Palette {
    let mut items = Vec::new();
    for cat in raw["categories"].as_array().into_iter().flatten() {
        let category = cat["id"].as_str().unwrap_or("").to_string();
        for it in cat["items"].as_array().into_iter().flatten() {
            let s = |k: &str| it.get(k).and_then(|x| x.as_str()).map(str::to_string);
            let f = |k: &str, d: f64| it.get(k).and_then(|x| x.as_f64()).unwrap_or(d);
            let kind = match it["kind"].as_str().unwrap_or("point") {
                "linear" => Kind::Linear,
                "outline" => Kind::Outline,
                "stair" => Kind::Stair,
                "run" => Kind::Run,
                "embed" => Kind::Embed,
                _ => Kind::Point,
            };
            let parts = it["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Part::from_json(p).ok())
                .collect();
            let ports = it["ports"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| PortSpec {
                    name: p["name"].as_str().unwrap_or("Port").to_string(),
                    at: v3(p.get("at")),
                    dir: v3(p.get("dir")),
                    flow: p["flow"].as_str().unwrap_or("SOURCEANDSINK").to_string(),
                    kind: p["kind"].as_str().unwrap_or("PIPE").to_string(),
                    system: p["system"].as_str().map(str::to_string),
                    diameter: p["d"].as_f64(),
                })
                .collect();
            let label = labels(&it["label"]);
            items.push(Item {
                id: s("id").unwrap_or_default(),
                icon: s("icon").unwrap_or_default(),
                category: category.clone(),
                label_en: label[0].clone(),
                label,
                kind,
                class: s("class").unwrap_or_default(),
                predefined_type: s("predefined_type"),
                object_type: s("object_type"),
                elevation: f("elevation", 0.0),
                parts,
                ports,
                profile: it.get("profile").and_then(Section::from_json),
                fitting: s("fitting"),
                port_kind: s("port_kind"),
                system: s("system"),
                slope: f("slope", 0.0),
                mount: s("mount"),
                embed: it.get("embed").cloned().unwrap_or(J::Null),
                width: f("width", 0.0),
                height: f("height", 0.0),
                base: f("base", 0.0),
                thickness: f("thickness", 0.0),
                steps: it.get("steps").and_then(|x| x.as_u64()).unwrap_or(0),
            });
        }
    }
    Palette { raw, items }
}

/// The palette file as JSON (C15: the stair norms).
pub(super) fn palette_raw() -> &'static J {
    &palette().raw
}

pub(super) fn palette() -> &'static Palette {
    static P: OnceLock<Palette> = OnceLock::new();
    P.get_or_init(|| {
        parse(serde_json::from_str(PALETTE_JSON).expect("assets/palette.json is JSON (checked by the tests)"))
    })
}

/// C13.3: the person's own ready elements (`palette.user.json`, the same format), added by `palette_add`. A new file
/// replaces the one added before. Kept for the life of the process, as the built-in palette is.
static USER: RwLock<Option<&'static Palette>> = RwLock::new(None);

pub(super) fn user() -> Option<&'static Palette> {
    *USER.read().unwrap_or_else(|e| e.into_inner())
}

/// The rules of a system type (`SEWAGE`, `REFRIGERATION` ...): bend and tee angles, the kink a joint takes, the gap
/// to a wall and around a pipe in its opening, whether its pipes pass one opening together (`bundle`), the kind of
/// its openings for the factory. From `systems` of `assets/palette.json`, each with its `source`.
pub(super) fn system_rules(system: &str) -> Option<&'static J> {
    palette().raw["systems"].get(system).filter(|v| v.is_object())
}

/// The distances of openings for runs (`openings` of `assets/palette.json`): to a door, a window and the end of the
/// wall, and between openings (`2d`: twice the larger size).
pub(super) fn opening_rules() -> &'static J {
    &palette().raw["openings"]
}

/// The rules of sleeves (`default`, `gap_min`, `materials`) and the sets of sleeve pipes: the built-in ones, then the
/// person's own (`sleeves.sets` of their palette file; `sleeves.default` there chooses the set).
pub(super) fn sleeve_rules() -> &'static J {
    &palette().raw["sleeves"]
}

/// The sleeve pipes of a set (or of the default set): `[outside diameter, wall]` in metres, the smallest first, with
/// the id of the set and its material.
pub(super) fn sleeve_pipes(set: Option<&str>) -> Option<(String, String, Vec<(f64, f64)>)> {
    let own = user().map(|u| &u.raw["sleeves"]);
    let wanted = set
        .map(str::to_string)
        .or_else(|| own.and_then(|o| o["default"].as_str()).map(str::to_string))
        .or_else(|| sleeve_rules()["default"].as_str().map(str::to_string))?;
    let mut all: Vec<&J> = sleeve_rules()["sets"].as_array().into_iter().flatten().collect();
    if let Some(o) = own {
        all.extend(o["sets"].as_array().into_iter().flatten());
    }
    let s = all.into_iter().rev().find(|s| s["id"].as_str() == Some(wanted.as_str()))?;
    let mut pipes: Vec<(f64, f64)> = s["pipes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p.get(0)?.as_f64()? / 1000.0, p.get(1)?.as_f64()? / 1000.0)))
        .filter(|(d, w)| *d > 0.0 && *w > 0.0 && 2.0 * w < *d)
        .collect();
    pipes.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some((wanted, s["material"].as_str().unwrap_or("pvc").to_string(), pipes))
}

/// The sleeve sets as the palette shows them.
fn sleeves_json(lang: &str) -> J {
    let r = sleeve_rules();
    let one = |x: &J, mine: bool| json!({"id": x["id"], "name": said(&x["name"], lang), "material": x["material"], "pipes": x["pipes"], "source": x["source"], "user": mine});
    let mut sets: Vec<J> = r["sets"].as_array().into_iter().flatten().map(|x| one(x, false)).collect();
    if let Some(u) = user() {
        sets.extend(u.raw["sleeves"]["sets"].as_array().into_iter().flatten().map(|x| one(x, true)));
    }
    json!({"default": sleeve_pipes(None).map(|x| x.0), "gap_min": r["gap_min"], "source": r["source"], "sets": sets})
}

/// The kind of a material (`structure`, `insulation`, `finish`, `membrane`, `air`) by its id or its name in any
/// language; `None` for a name the palette does not know.
pub(super) fn material_kind(id_or_name: &str) -> Option<String> {
    for (m, _) in every_material() {
        let hit = m["id"].as_str() == Some(id_or_name)
            || m["name"].as_object().is_some_and(|o| o.values().any(|v| v.as_str() == Some(id_or_name)))
            || m["name"].as_str() == Some(id_or_name);
        if hit {
            return m["category"].as_str().map(str::to_string);
        }
    }
    None
}

/// The name of a set of sleeve pipes in a language (its id when the palette does not know it).
pub(super) fn sleeve_set_name(id: &str, lang: &str) -> String {
    let own = user().map(|u| &u.raw["sleeves"]["sets"]);
    let found = sleeve_rules()["sets"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(own.and_then(|o| o.as_array()).into_iter().flatten()).rfind(|s| s["id"].as_str() == Some(id))
        .map(|s| said(&s["name"], lang))
        .filter(|n| !n.is_empty());
    found.unwrap_or_else(|| id.to_string())
}

/// The name of a sleeve material for IFC and in a language.
pub(super) fn sleeve_material(id: &str, lang: &str) -> (String, String) {
    let m = &sleeve_rules()["materials"][id];
    let ifc = m["ifc"].as_str().unwrap_or(id).to_string();
    let shown = said(&m["name"], lang);
    (ifc.clone(), if shown.is_empty() { ifc } else { shown })
}

/// A text of the palette in a language: `{"en", "ru", "zh", "es", "th"}` or a plain string.
fn said(v: &J, lang: &str) -> String {
    match v {
        J::String(s) => s.clone(),
        J::Object(o) => {
            // a language the palette names exactly (th), else that of the app (en, ru, zh, es), else English
            let exact = lang.get(..2).map(str::to_ascii_lowercase).unwrap_or_default();
            let key = LANGS[lang_index(lang)];
            o.get(exact.as_str()).or_else(|| o.get(key)).or_else(|| o.get("en")).and_then(|x| x.as_str()).unwrap_or("").to_string()
        }
        _ => String::new(),
    }
}

/// The materials of the built-in palette and of the person's own (`user: true` for those).
fn every_material() -> Vec<(&'static J, bool)> {
    let mut out: Vec<(&'static J, bool)> = palette().raw["materials"].as_array().into_iter().flatten().map(|m| (m, false)).collect();
    if let Some(u) = user() {
        out.extend(u.raw["materials"].as_array().into_iter().flatten().map(|m| (m, true)));
    }
    out
}

/// The wall types of the built-in palette and of the person's own.
fn every_wall_type() -> Vec<(&'static J, bool)> {
    let mut out: Vec<(&'static J, bool)> = palette().raw["wall_types"].as_array().into_iter().flatten().map(|t| (t, false)).collect();
    if let Some(u) = user() {
        out.extend(u.raw["wall_types"].as_array().into_iter().flatten().map(|t| (t, true)));
    }
    out
}

/// A material by its id or by its name in any language: its name in `lang` and whether it is a ventilated layer (an
/// air gap). A name the palette does not know is a material of the person's own words, taken as it is.
pub(super) fn material(id_or_name: &str, lang: &str) -> (String, bool) {
    for (m, _) in every_material() {
        let names = &m["name"];
        let named = m["id"].as_str() == Some(id_or_name)
            || match names {
                J::Object(o) => o.values().any(|v| v.as_str() == Some(id_or_name)),
                J::String(s) => s == id_or_name,
                _ => false,
            };
        if named {
            return (said(names, lang), m["ventilated"].as_bool().unwrap_or(false));
        }
    }
    (id_or_name.to_string(), false)
}

/// A wall type by its id or its name (in any language), its layers with the names of their materials in `lang`:
/// `{id, name, layers: [{material, name, thickness, ventilated}], thickness, user, source}`.
pub(super) fn wall_type(id: &str, lang: &str) -> Option<J> {
    every_wall_type().into_iter().find(|(t, _)| {
        t["id"].as_str() == Some(id)
            || match &t["name"] {
                J::Object(o) => o.values().any(|v| v.as_str() == Some(id)),
                J::String(s) => s == id,
                _ => false,
            }
    })
    .map(|(t, mine)| wall_type_json(t, mine, lang))
}

fn wall_type_json(t: &J, mine: bool, lang: &str) -> J {
    let layers: Vec<J> = t["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            let m = l["material"].as_str().unwrap_or("");
            let (name, ventilated) = material(m, lang);
            let ventilated = l["ventilated"].as_bool().unwrap_or(ventilated);
            json!({"material": m, "name": name, "thickness": l["thickness"], "ventilated": ventilated})
        })
        .collect();
    let thickness: f64 = layers.iter().filter_map(|l| l["thickness"].as_f64()).sum();
    json!({
        "id": t["id"], "name": said(&t["name"], lang), "layers": layers,
        "thickness": (thickness * 1e6).round() / 1e6, "user": mine, "source": t["source"],
    })
}

/// What is wrong with the wall types and materials of a palette file of the person's own.
fn wall_type_problems(raw: &J) -> Vec<String> {
    let mut out = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for (k, m) in raw["materials"].as_array().into_iter().flatten().enumerate() {
        let id = m["id"].as_str().unwrap_or("");
        if id.is_empty() || said(&m["name"], "en").is_empty() {
            out.push(format!("material {}: needs an id and a name", k + 1));
        } else if palette().raw["materials"].as_array().into_iter().flatten().any(|b| b["id"].as_str() == Some(id)) || !ids.insert(format!("m:{id}")) {
            out.push(format!("material {id}: the id is taken"));
        }
    }
    for (k, t) in raw["wall_types"].as_array().into_iter().flatten().enumerate() {
        let id = t["id"].as_str().unwrap_or("");
        let what = if id.is_empty() { format!("wall type {}", k + 1) } else { format!("wall type {id}") };
        if id.is_empty() || said(&t["name"], "en").is_empty() {
            out.push(format!("{what}: needs an id and a name"));
            continue;
        }
        if palette().raw["wall_types"].as_array().into_iter().flatten().any(|b| b["id"].as_str() == Some(id)) || !ids.insert(format!("w:{id}")) {
            out.push(format!("{what}: the id is taken"));
        }
        let layers = t["layers"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        if layers.is_empty() {
            out.push(format!("{what}: no layers"));
        }
        for (n, l) in layers.iter().enumerate() {
            if l["material"].as_str().unwrap_or("").is_empty() {
                out.push(format!("{what}, layer {}: no material", n + 1));
            }
            if !l["thickness"].as_f64().is_some_and(|x| x.is_finite() && x > 0.0 && x <= 2.0) {
                out.push(format!("{what}, layer {}: the thickness is metres above 0 and up to 2", n + 1));
            }
        }
    }
    out
}

pub(super) fn item(id: &str) -> Option<&'static Item> {
    palette().items.iter().find(|i| i.id == id).or_else(|| user().and_then(|u| u.items.iter().find(|i| i.id == id)))
}

/// What is wrong with an item of a palette: the rules every built-in item keeps (the test `the_palette_speaks_ifc4`
/// runs the same function), so that a file of the person's own is held to them too.
pub(super) fn problems(it: &Item, raw: &J) -> Vec<String> {
    let schema = ifc::schema::ifc4();
    let mut out = Vec::new();
    let mut need = |ok: bool, what: String| {
        if !ok {
            out.push(format!("{}: {what}", if it.id.is_empty() { "?" } else { &it.id }));
        }
    };
    need(!it.id.is_empty(), "no id".into());
    need(!it.icon.is_empty() && it.label.iter().all(|l| !l.is_empty()), "no icon or no label".into());
    let systems = enum_values(schema, "IfcDistributionSystem", "PredefinedType");
    match schema.entity(&it.class) {
        None => need(false, format!("no class {}", it.class)),
        Some(e) => need(!e.abstract_ && schema.is_a(&e.name, "IfcElement"), format!("{} is not an element class that can be made", it.class)),
    }
    if let Some(pt) = &it.predefined_type {
        let ok = enum_values(schema, &it.class, "PredefinedType");
        need(ok.contains(pt), format!("{pt} is not a predefined type of {}", it.class));
        need(pt != "USERDEFINED" || it.object_type.is_some(), "USERDEFINED needs object_type".into());
    }
    if let Some(f) = &it.fitting {
        need(enum_values(schema, f, "PredefinedType").contains(&"BEND".to_string()), format!("{f} has no BEND"));
    }
    if let Some(sy) = &it.system {
        need(systems.contains(sy), format!("{sy} is not a system type"));
    }
    match it.kind {
        Kind::Point => need(!it.parts.is_empty(), "no parts".into()),
        Kind::Run => need(it.profile.is_some() && it.fitting.is_some() && it.port_kind.is_some(), "a run needs profile, fitting and port_kind".into()),
        Kind::Linear | Kind::Stair => need(it.width > 0.0 && it.height > 0.0, "width and height must be greater than zero".into()),
        Kind::Outline => need(it.thickness > 0.0, "thickness must be greater than zero".into()),
        Kind::Embed => need(it.embed.is_object(), "embed must be an object: the parameters of add_embed".into()),
    }
    for p in &it.ports {
        need(["PIPE", "DUCT", "CABLE", "CABLECARRIER"].contains(&p.kind.as_str()), format!("port {}: kind {}", p.name, p.kind));
        need(["SOURCE", "SINK", "SOURCEANDSINK"].contains(&p.flow.as_str()), format!("port {}: flow {}", p.name, p.flow));
        need(p.system.as_ref().is_some_and(|s| systems.contains(s)), format!("port {}: system {:?}", p.name, p.system));
        need(
            crate::ifc_doc::ifc_edit::unit(p.dir).is_some() && p.diameter.is_some_and(|d| d > 0.0),
            format!("port {}: a direction and a diameter greater than zero", p.name),
        );
    }
    // every part reads (a broken part is left out by `parse`)
    let written = raw["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|c| c["items"].as_array().into_iter().flatten())
        .find(|i| i["id"].as_str() == Some(&it.id))
        .and_then(|i| i["parts"].as_array().map(|a| a.len()))
        .unwrap_or(0);
    need(it.parts.len() == written, format!("{} of {written} parts read", it.parts.len()));
    out
}

/// `palette_add {file}`: the person's own palette joins the built-in one (C13.3).
pub(crate) fn op_palette_add(path: &str) -> Result<J, ApiErr> {
    let text = std::fs::read_to_string(path).map_err(|e| err("io", format!("cannot read the palette file: {e}")))?;
    let raw: J = serde_json::from_str(&text).map_err(|e| {
        ApiErr::from(crate::refusal::Refusal::bad("palette_bad_file", format!("the palette file is not JSON: {e}")).param("file"))
    })?;
    let written: usize = raw["categories"].as_array().map(|c| c.iter().map(|x| x["items"].as_array().map_or(0, |a| a.len())).sum()).unwrap_or(0);
    let extras = raw["wall_types"].as_array().is_some_and(|a| !a.is_empty()) || raw["materials"].as_array().is_some_and(|a| !a.is_empty());
    let mut bad_items: Vec<String> = wall_type_problems(&raw);
    let pal = parse(raw);
    if (pal.items.is_empty() && !extras) || pal.items.len() != written {
        bad_items.push(format!("{} items read of {written} (the format is that of assets/palette.json: categories with items)", pal.items.len()));
    }
    let mut ids = std::collections::HashSet::new();
    for it in &pal.items {
        if palette().items.iter().any(|b| b.id == it.id) {
            bad_items.push(format!("{}: the built-in palette has this id", it.id));
        }
        if !ids.insert(it.id.clone()) {
            bad_items.push(format!("{}: two items with this id", it.id));
        }
        bad_items.extend(problems(it, &pal.raw));
    }
    if !bad_items.is_empty() {
        let first = bad_items.iter().take(5).cloned().collect::<Vec<_>>().join("; ");
        return Err(crate::refusal::Refusal::bad("palette_bad_file", format!("the palette file has {} problems: {first}", bad_items.len()))
            .param("file")
            .details(json!({"problems": bad_items.iter().take(100).collect::<Vec<_>>()}))
            .into());
    }
    let n = pal.items.len();
    let cats: Vec<String> = pal.raw["categories"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(str::to_string)).collect();
    let leaked: &'static Palette = Box::leak(Box::new(pal));
    *USER.write().unwrap_or_else(|e| e.into_inner()) = Some(leaked);
    let types = leaked.raw["wall_types"].as_array().map_or(0, |a| a.len());
    Ok(json!({"added": n, "categories": cats, "wall_types": types}))
}

// ------------------------------------------------------------------------------------------------ the op `palette`

/// Which of the languages: 0 English, 1 Russian, 2 Chinese, 3 Spanish (of Mexico, С31), 4 Thai.
fn lang_index(lang: &str) -> usize {
    match lang.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "ru" => 1,
        "zh" => 2,
        "es" => 3,
        "th" => 4,
        _ => 0,
    }
}

/// The words of the form fields, in the languages of the app.
fn field_label(key: &str, l: usize) -> &'static str {
    let t: [&str; 5] = match key {
        "name" => ["Name", "Имя", "名称", "Nombre", "รายการ"],
        "size" => ["Size x, y, z (m)", "Размеры x, y, z (м)", "尺寸 x, y, z（米）", "Medida x, y, z (m)", "ขนาด x, y, z (ม.)"],
        "elevation" => ["Height above the floor (m)", "Высота над полом (м)", "离地高度（米）", "Altura sobre el piso (m)", "ความสูงเหนือพื้น (ม.)"],
        "rotation" => ["Turn (degrees)", "Поворот (градусы)", "旋转（度）", "Giro (grados)", "หมุน (องศา)"],
        "diameter" => ["Diameter (m)", "Диаметр (м)", "直径（米）", "Diámetro (m)", "เส้นผ่านศูนย์กลาง (ม.)"],
        "width" => ["Width (m)", "Ширина (м)", "宽度（米）", "Ancho (m)", "ความกว้าง (ม.)"],
        "height" => ["Height (m)", "Высота (м)", "高度（米）", "Alto (m)", "ความสูง (ม.)"],
        "slope" => ["Slope (m per m)", "Уклон (м на м)", "坡度（米/米）", "Pendiente (m por m)", "ความลาด (ม. ต่อ ม.)"],
        "bend_radius" => [
            "Bend radius (m, 0: automatic)",
            "Радиус отвода (м, 0 — сам)",
            "弯头半径（米，0为自动）",
            "Radio del codo (m, 0: automático)",
            "รัศมีข้องอ (ม., 0: อัตโนมัติ)",
        ],
        "start" => ["Start x, y (m)", "Начало x, y (м)", "起点 x, y（米）", "Inicio x, y (m)", "จุดเริ่ม x, y (ม.)"],
        "end" => ["End x, y (m)", "Конец x, y (м)", "终点 x, y（米）", "Fin x, y (m)", "จุดปลาย x, y (ม.)"],
        "base" => [
            "Bottom against the floor (m)",
            "Низ относительно пола (м)",
            "底部相对地面（米）",
            "Fondo respecto al piso (m)",
            "ท้องเทียบกับพื้น (ม.)",
        ],
        "points" => [
            "Corners x, y (m), one per line",
            "Углы x, y (м), по одному в строке",
            "角点 x, y（米），每行一个",
            "Esquinas x, y (m), una por línea",
            "มุม x, y (ม.) บรรทัดละจุด",
        ],
        "thickness" => ["Thickness (m)", "Толщина (м)", "厚度（米）", "Espesor (m)", "ความหนา (ม.)"],
        "steps" => ["Steps", "Ступеней", "踏步数", "Escalones", "จำนวนขั้น"],
        "plate" => ["Plate: along, up, thickness (m)", "Пластина: вдоль, вверх, толщина (м)", "钢板：长、高、厚（米）", "Placa: largo, alto, espesor (m)", "แผ่น: ยาว สูง หนา (ม.)"],
        "anchors" => ["Anchors along, up", "Анкеров вдоль, вверх", "锚筋数：横向、竖向", "Anclas a lo largo, a lo alto", "เหล็กยึดตามยาว ตามสูง"],
        "d" => ["Diameter of an anchor (m)", "Диаметр анкера (м)", "锚筋直径（米）", "Diámetro del ancla (m)", "ขนาดเหล็กยึด (ม.)"],
        "count" => ["Bolts along, across", "Болтов вдоль, поперёк", "螺栓数：横向、纵向", "Pernos a lo largo, a lo ancho", "สลักเกลียวตามยาว ตามขวาง"],
        "spacing" => ["From bolt to bolt along, across (m)", "Между болтами вдоль, поперёк (м)", "螺栓间距：横向、纵向（米）", "Entre pernos a lo largo, a lo ancho (m)", "ระยะสลักเกลียวตามยาว ตามขวาง (ม.)"],
        "out" => ["Out of the concrete (m)", "Над бетоном (м)", "露出混凝土（米）", "Fuera del concreto (m)", "ยื่นจากคอนกรีต (ม.)"],
        "turn" => ["Turn on the face (degrees)", "Поворот на грани (градусы)", "在表面内旋转（度）", "Giro sobre la cara (grados)", "หมุนบนผิว (องศา)"],
        _ => [""; 5],
    };
    t[l]
}

fn num_text(x: f64) -> String {
    let s = format!("{:.6}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// The fields of the form of an item: `{key, kind, label, default}`; `kind` is number, int, text, point, point3
/// or points, as the app's forms have them. The place (`at`, or the path of a run) is not a field: the screen takes it
/// from a touch, an agent passes it.
fn fields(it: &Item, l: usize) -> Vec<J> {
    let f = |key: &str, kind: &str, default: String| json!({"key": key, "kind": kind, "label": field_label(key, l), "default": default});
    let mut out = Vec::new();
    match it.kind {
        Kind::Point => {
            let s = parts_size(&it.parts);
            out.push(f(
                "size",
                "point3",
                format!("{}, {}, {}", num_text(s[0]), num_text(s[1]), num_text(s[2])),
            ));
            out.push(f("elevation", "number", num_text(it.elevation)));
            out.push(f("rotation", "number", "0".into()));
        }
        Kind::Run => {
            match it.profile {
                Some(Section::Rect(w, h)) => {
                    out.push(f("width", "number", num_text(w)));
                    out.push(f("height", "number", num_text(h)));
                }
                Some(Section::Circle(d)) => out.push(f("diameter", "number", num_text(d))),
                None => out.push(f("diameter", "number", "0.02".into())),
            }
            out.push(f("elevation", "number", num_text(it.elevation)));
            let falls = it.slope > 0.0 || matches!(it.system.as_deref(), Some("SEWAGE" | "DRAINAGE"));
            if falls {
                out.push(f("slope", "number", num_text(it.slope)));
            }
            out.push(f("bend_radius", "number", "0".into()));
        }
        Kind::Linear => {
            out.push(f("start", "point", "0, 0".into()));
            out.push(f("end", "point", "3, 0".into()));
            out.push(f("width", "number", num_text(it.width)));
            out.push(f("height", "number", num_text(it.height)));
            out.push(f("base", "number", num_text(it.base)));
        }
        Kind::Outline => {
            out.push(f("points", "points", "0, 0\n5, 0\n5, 4\n0, 4".into()));
            out.push(f("thickness", "number", num_text(it.thickness)));
            out.push(f("elevation", "number", num_text(it.elevation)));
        }
        Kind::Stair => {
            out.push(f("start", "point", "0, 0".into()));
            out.push(f("end", "point", "3.4, 0".into()));
            out.push(f("width", "number", num_text(it.width)));
            out.push(f("height", "number", num_text(it.height)));
            out.push(f("steps", "int", it.steps.to_string()));
        }
        Kind::Embed => {
            let list = |key: &str| it.embed[key].as_array().map(|a| a.iter().filter_map(J::as_f64).map(num_text).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let bolt = it.embed["bolt"].is_string();
            if !bolt {
                out.push(f("plate", "point3", list("plate")));
                out.push(f("anchors", "point", list("anchors")));
            }
            out.push(f("d", "number", num_text(it.embed["d"].as_f64().unwrap_or(0.01))));
            if bolt {
                out.push(f("count", "point", list("count")));
                out.push(f("spacing", "point", list("spacing")));
                out.push(f("out", "number", num_text(it.embed["out"].as_f64().unwrap_or(0.1))));
            }
            out.push(f("turn", "number", "0".into()));
        }
    }
    out.push(f("name", "text", it.label[l].clone()));
    out
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Point => "point",
        Kind::Linear => "linear",
        Kind::Outline => "outline",
        Kind::Stair => "stair",
        Kind::Run => "run",
        Kind::Embed => "embed",
    }
}

const LANGS: [&str; 5] = ["en", "ru", "zh", "es", "th"];

/// `palette {lang?}`.
pub(crate) fn op_palette(v: &J) -> Result<J, ApiErr> {
    let lang = v.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    let l = lang_index(lang);
    let pal = palette();
    let mine = user();
    let mut cats = Vec::new();
    // the built-in categories, then the person's own that the built-in palette does not have
    let mut cat_list: Vec<&J> = pal.raw["categories"].as_array().into_iter().flatten().collect();
    if let Some(u) = mine {
        for c in u.raw["categories"].as_array().into_iter().flatten() {
            if !cat_list.iter().any(|b| b["id"] == c["id"]) {
                cat_list.push(c);
            }
        }
    }
    let every: Vec<(&Item, bool)> =
        pal.items.iter().map(|i| (i, false)).chain(mine.into_iter().flat_map(|u| u.items.iter().map(|i| (i, true)))).collect();
    for cat in cat_list {
        let id = cat["id"].as_str().unwrap_or("");
        let items: Vec<J> = every
            .iter()
            .filter(|(i, _)| i.category == id)
            .map(|(i, own)| {
                let i = *i;
                let mut o = json!({
                    "id": i.id, "icon": i.icon, "label": i.label[l], "kind": kind_name(i.kind),
                    "class": i.class, "predefined_type": i.predefined_type, "object_type": i.object_type,
                    "elevation": i.elevation, "fields": fields(i, l),
                });
                match i.kind {
                    Kind::Point => {
                        o["size"] = json!(parts_size(&i.parts));
                        o["mount"] = json!(i.mount.as_deref().unwrap_or("floor"));
                        o["ports"] = json!(i.ports.iter().map(|p| json!({"name": p.name, "kind": p.kind, "flow": p.flow, "system_type": p.system, "diameter": p.diameter})).collect::<Vec<_>>());
                    }
                    Kind::Run => {
                        o["profile"] = i.profile.map(Section::to_json).unwrap_or(J::Null);
                        o["system_type"] = json!(i.system);
                        o["port_kind"] = json!(i.port_kind);
                        o["fitting_class"] = json!(i.fitting);
                        o["slope"] = json!(i.slope);
                    }
                    Kind::Embed => o["embed"] = i.embed.clone(),
                    _ => {}
                }
                if *own {
                    o["user"] = json!(true);
                }
                o
            })
            .collect();
        cats.push(json!({"id": id, "label": labels(&cat["label"])[l], "items": items}));
    }
    Ok(json!({
        "version": pal.raw["version"],
        "lang": LANGS[l],
        "total": every.len(),
        "user_items": mine.map_or(0, |u| u.items.len()),
        "categories": cats,
        // C15.2: the kinds of door add_door takes
        "door_kinds": super::ifc_door::kinds_json(),
        // the rules of the systems and of openings for runs, with their sources
        "systems": pal.raw["systems"],
        "openings": pal.raw["openings"],
        "materials": every_material()
            .into_iter()
            .map(|(m, mine)| json!({"id": m["id"], "name": said(&m["name"], lang), "category": m["category"], "ventilated": m["ventilated"].as_bool().unwrap_or(false), "user": mine}))
            .collect::<Vec<_>>(),
        "wall_types": every_wall_type().into_iter().map(|(t, mine)| wall_type_json(t, mine, lang)).collect::<Vec<_>>(),
        "sleeves": sleeves_json(lang),
    }))
}

// ------------------------------------------------------------------------------------------------ the op `classes`

/// `classes {schema?, root?, q?}`: the classes `add_element` can make, below `root` (default `IfcElement`).
pub(crate) fn op_classes(v: &J) -> Result<J, ApiErr> {
    let name = v.get("schema").and_then(|x| x.as_str()).unwrap_or("IFC4");
    let version = ifc::SchemaVersion::from_header_token(name)
        .ok_or_else(|| err("bad_args", format!("unknown schema {name} (IFC2X3, IFC4, IFC4X3)")))?;
    let schema = ifc::schema::for_version(version).map_err(|e| err("bad_args", format!("schema {name}: {e}")))?;
    let root = v.get("root").and_then(|x| x.as_str()).unwrap_or("IfcElement");
    if schema.entity(root).is_none() {
        return Err(err("bad_args", format!("{root} is not a class of {}", schema.name())));
    }
    let q = v.get("q").and_then(|x| x.as_str()).unwrap_or("").to_ascii_lowercase();
    let mut out = Vec::new();
    for class in std::iter::once(root).chain(schema.subtypes(root)) {
        let Some(e) = schema.entity(class) else { continue };
        if e.abstract_ || !schema.is_a(&e.name, "IfcElement") || schema.is_a(&e.name, "IfcFeatureElement") {
            continue;
        }
        if !q.is_empty() && !e.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        let tc = format!("{}Type", e.name);
        let type_class = schema.entity(&tc).filter(|d| !d.abstract_).map(|d| d.name.clone());
        out.push(json!({
            "class": e.name,
            "group": e.supertype(),
            "predefined_types": enum_values(schema, &e.name, "PredefinedType"),
            "type_class": type_class,
        }));
    }
    Ok(json!({"schema": schema.name(), "root": root, "total": out.len(), "classes": out}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every class, PredefinedType, system type and port of the palette exists in IFC4: a typo in the JSON would
    /// otherwise show only when someone presses that button.
    #[test]
    fn the_palette_speaks_ifc4() {
        let raw: J = serde_json::from_str(PALETTE_JSON).expect("palette.json is JSON");
        let schema = ifc::schema::ifc4();
        let pal = parse(raw.clone());
        let n: usize = raw["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["items"].as_array().unwrap().len())
            .sum();
        assert_eq!(pal.items.len(), n, "every item was read");
        assert!(n >= 50, "{n}");
        let systems = enum_values(schema, "IfcDistributionSystem", "PredefinedType");
        let mut ids = std::collections::HashSet::new();
        for it in &pal.items {
            assert!(ids.insert(it.id.clone()), "two items {}", it.id);
            // the rules a file of the person's own is held to (palette_add)
            let wrong = problems(it, &raw);
            assert!(wrong.is_empty(), "{wrong:?}");
            assert!(
                !it.icon.is_empty() && it.label.iter().all(|l| !l.is_empty()),
                "{}",
                it.id
            );
            let e = schema
                .entity(&it.class)
                .unwrap_or_else(|| panic!("{}: no class {}", it.id, it.class));
            assert!(
                !e.abstract_ && schema.is_a(&e.name, "IfcElement"),
                "{}: {}",
                it.id,
                it.class
            );
            if let Some(pt) = &it.predefined_type {
                let ok = enum_values(schema, &it.class, "PredefinedType");
                assert!(ok.contains(pt), "{}: {pt} not in {ok:?}", it.id);
                assert!(pt != "USERDEFINED" || it.object_type.is_some(), "{}", it.id);
            }
            if let Some(f) = &it.fitting {
                assert!(
                    enum_values(schema, f, "PredefinedType").contains(&"BEND".to_string()),
                    "{}: {f}",
                    it.id
                );
            }
            if let Some(s) = &it.system {
                assert!(systems.contains(s), "{}: {s}", it.id);
            }
            match it.kind {
                Kind::Point => assert!(!it.parts.is_empty(), "{}: no parts", it.id),
                Kind::Run => assert!(
                    it.profile.is_some() && it.fitting.is_some() && it.port_kind.is_some(),
                    "{}",
                    it.id
                ),
                Kind::Linear | Kind::Stair => assert!(it.width > 0.0 && it.height > 0.0, "{}", it.id),
                Kind::Outline => assert!(it.thickness > 0.0, "{}", it.id),
                Kind::Embed => assert!(super::super::ifc_embed::understood(&it.embed), "{}", it.id),
            }
            for p in &it.ports {
                assert!(
                    ["PIPE", "DUCT", "CABLE", "CABLECARRIER"].contains(&p.kind.as_str()),
                    "{}: {}",
                    it.id,
                    p.kind
                );
                assert!(
                    ["SOURCE", "SINK", "SOURCEANDSINK"].contains(&p.flow.as_str()),
                    "{}: {}",
                    it.id,
                    p.flow
                );
                assert!(
                    p.system.as_ref().is_some_and(|s| systems.contains(s)),
                    "{}: {:?}",
                    it.id,
                    p.system
                );
                assert!(
                    crate::ifc_doc::ifc_edit::unit(p.dir).is_some() && p.diameter.is_some_and(|d| d > 0.0),
                    "{}: {}",
                    it.id,
                    p.name
                );
            }
            // every part reads (a broken part is left out by `parse`)
            assert_eq!(it.parts.len(), raw_parts(&raw, &it.id), "{}", it.id);
        }
    }

    fn raw_parts(raw: &J, id: &str) -> usize {
        raw["categories"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["items"].as_array().unwrap())
            .find(|i| i["id"] == id)
            .and_then(|i| i["parts"].as_array().map(Vec::len))
            .unwrap_or(0)
    }

    #[test]
    fn the_op_speaks_three_languages_and_gives_the_fields_of_each_kind() {
        let ru = op_palette(&json!({"lang": "ru"})).unwrap();
        assert_eq!(ru["lang"], "ru");
        let cats = ru["categories"].as_array().unwrap();
        assert_eq!(cats[0]["label"], "Строительство");
        let all: Vec<&J> = cats.iter().flat_map(|c| c["items"].as_array().unwrap()).collect();
        let vrf = all.iter().find(|i| i["id"] == "vrf_wall").unwrap();
        assert_eq!(vrf["label"], "Настенный внутренний блок");
        let keys: Vec<&str> = vrf["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys, ["size", "elevation", "rotation", "name"]);
        let sewer = all.iter().find(|i| i["id"] == "run_sewer_110").unwrap();
        let keys: Vec<&str> = sewer["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys, ["diameter", "elevation", "slope", "bend_radius", "name"]);
        let zh = op_palette(&json!({"lang": "zh"})).unwrap();
        let of = |all: &Value, id: &str| all["categories"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap().clone();
        assert_eq!(of(&zh, "hvac")["label"], "空调");
        // С31: the Spanish of Mexico, the words of the forms too
        let es = op_palette(&json!({"lang": "es"})).unwrap();
        assert_eq!(es["lang"], "es");
        let air = of(&es, "hvac");
        assert_eq!(air["label"], "Aire acondicionado");
        let first = &air["items"][0];
        assert!(first["fields"].as_array().unwrap().iter().all(|f| !f["label"].as_str().unwrap().is_empty()), "{first}");
    }

    #[test]
    fn every_text_of_the_palette_is_in_every_language_of_the_app() {
        // С31: en, ru, zh and es for each of the texts (the names of items, categories, materials, wall types, sleeves)
        fn walk(v: &J, n: &mut usize) {
            match v {
                J::Object(o) if o.get("en").is_some_and(|x| x.is_string()) && o.contains_key("ru") => {
                    for k in ["en", "ru", "zh", "es", "th"] {
                        assert!(o.get(k).and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty()), "no {k} in {v}");
                    }
                    *n += 1;
                }
                J::Object(o) => o.values().for_each(|x| walk(x, n)),
                J::Array(a) => a.iter().for_each(|x| walk(x, n)),
                _ => {}
            }
        }
        let raw: J = serde_json::from_str(include_str!("../../assets/palette.json")).unwrap();
        let mut n = 0;
        walk(&raw, &mut n);
        assert!(n >= 106, "{n} texts");
        for key in ["name", "size", "elevation", "rotation", "diameter", "width", "height", "slope", "bend_radius", "start", "end", "base", "points", "thickness", "steps"] {
            for l in 0..4 {
                assert!(!field_label(key, l).is_empty(), "{key} in language {l}");
            }
        }
    }

    #[test]
    fn classes_are_the_concrete_elements_with_their_types() {
        let c = op_classes(&json!({})).unwrap();
        let list = c["classes"].as_array().unwrap();
        let pipe = list.iter().find(|x| x["class"] == "IfcPipeSegment").unwrap();
        assert!(pipe["predefined_types"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "RIGIDSEGMENT"));
        assert_eq!(pipe["type_class"], "IfcPipeSegmentType");
        assert!(list
            .iter()
            .all(|x| x["class"] != "IfcElement" && x["class"] != "IfcOpeningElement"));
        assert!(list.len() > 100, "{}", list.len());
        let q = op_classes(&json!({"q": "terminal", "schema": "IFC4X3"})).unwrap();
        assert!(q["total"].as_u64().unwrap() >= 4 && q["schema"] == "IFC4X3_ADD2", "{q}");
    }
}
