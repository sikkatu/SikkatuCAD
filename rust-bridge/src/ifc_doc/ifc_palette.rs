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
use std::sync::OnceLock;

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
    pub label: [String; 3],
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

fn label3(v: &J) -> [String; 3] {
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let en = get("en");
    let or_en = |s: String| if s.is_empty() { en.clone() } else { s };
    [en.clone(), or_en(get("ru")), or_en(get("zh"))]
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
            let label = label3(&it["label"]);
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

pub(super) fn palette() -> &'static Palette {
    static P: OnceLock<Palette> = OnceLock::new();
    P.get_or_init(|| {
        parse(serde_json::from_str(PALETTE_JSON).expect("assets/palette.json is JSON (checked by the tests)"))
    })
}

pub(super) fn item(id: &str) -> Option<&'static Item> {
    palette().items.iter().find(|i| i.id == id)
}

// ------------------------------------------------------------------------------------------------ the op `palette`

/// Which of the three languages: 0 English, 1 Russian, 2 Chinese.
fn lang_index(lang: &str) -> usize {
    match lang.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "ru" => 1,
        "zh" => 2,
        _ => 0,
    }
}

/// The words of the form fields, in the three languages.
fn field_label(key: &str, l: usize) -> &'static str {
    let t: [&str; 3] = match key {
        "name" => ["Name", "Имя", "名称"],
        "size" => ["Size x, y, z (m)", "Размеры x, y, z (м)", "尺寸 x, y, z（米）"],
        "elevation" => ["Height above the floor (m)", "Высота над полом (м)", "离地高度（米）"],
        "rotation" => ["Turn (degrees)", "Поворот (градусы)", "旋转（度）"],
        "diameter" => ["Diameter (m)", "Диаметр (м)", "直径（米）"],
        "width" => ["Width (m)", "Ширина (м)", "宽度（米）"],
        "height" => ["Height (m)", "Высота (м)", "高度（米）"],
        "slope" => ["Slope (m per m)", "Уклон (м на м)", "坡度（米/米）"],
        "bend_radius" => [
            "Bend radius (m, 0: automatic)",
            "Радиус отвода (м, 0 — сам)",
            "弯头半径（米，0为自动）",
        ],
        "start" => ["Start x, y (m)", "Начало x, y (м)", "起点 x, y（米）"],
        "end" => ["End x, y (m)", "Конец x, y (м)", "终点 x, y（米）"],
        "base" => [
            "Bottom against the floor (m)",
            "Низ относительно пола (м)",
            "底部相对地面（米）",
        ],
        "points" => [
            "Corners x, y (m), one per line",
            "Углы x, y (м), по одному в строке",
            "角点 x, y（米），每行一个",
        ],
        "thickness" => ["Thickness (m)", "Толщина (м)", "厚度（米）"],
        "steps" => ["Steps", "Ступеней", "踏步数"],
        _ => ["", "", ""],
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
    }
}

const LANGS: [&str; 3] = ["en", "ru", "zh"];

/// `palette {lang?}`.
pub(crate) fn op_palette(v: &J) -> Result<J, ApiErr> {
    let lang = v.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    let l = lang_index(lang);
    let pal = palette();
    let mut cats = Vec::new();
    for cat in pal.raw["categories"].as_array().into_iter().flatten() {
        let id = cat["id"].as_str().unwrap_or("");
        let items: Vec<J> = pal
            .items
            .iter()
            .filter(|i| i.category == id)
            .map(|i| {
                let mut o = json!({
                    "id": i.id, "icon": i.icon, "label": i.label[l], "kind": kind_name(i.kind),
                    "class": i.class, "predefined_type": i.predefined_type, "object_type": i.object_type,
                    "elevation": i.elevation, "fields": fields(i, l),
                });
                match i.kind {
                    Kind::Point => {
                        o["size"] = json!(parts_size(&i.parts));
                        o["ports"] = json!(i.ports.iter().map(|p| json!({"name": p.name, "kind": p.kind, "flow": p.flow, "system_type": p.system, "diameter": p.diameter})).collect::<Vec<_>>());
                    }
                    Kind::Run => {
                        o["profile"] = i.profile.map(Section::to_json).unwrap_or(J::Null);
                        o["system_type"] = json!(i.system);
                        o["port_kind"] = json!(i.port_kind);
                        o["fitting_class"] = json!(i.fitting);
                        o["slope"] = json!(i.slope);
                    }
                    _ => {}
                }
                o
            })
            .collect();
        cats.push(json!({"id": id, "label": label3(&cat["label"])[l], "items": items}));
    }
    Ok(json!({
        "version": pal.raw["version"],
        "lang": LANGS[l],
        "total": pal.items.len(),
        "categories": cats,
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
        assert_eq!(zh["categories"][1]["label"], "空调");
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
