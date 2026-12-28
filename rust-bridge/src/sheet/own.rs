// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The title block of one's own organisation: a DXF or DWG with attributes, as every office has one. It is put into a sheet
//! as a block, its attributes are the graphs of the title block, and they stay attributes: another program asks for them.
//!
//! An attribute is known by its tag: the number of the graph (`1`, `ГРАФА_4`), or what the graph is called.

use acadrust::entities::{AttributeDefinition, AttributeEntity, EntityType, Insert};
use acadrust::tables::BlockRecord;
use acadrust::types::{Handle, Vector3};
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::form::Graphs;
use super::pen::{Sheet, FRAME};
use super::place::{Box4, NOTHING, P2};
use crate::refusal::Refusal;
use crate::view::ApiErr;

const MODEL: &str = "*Model_Space";

/// Tags without their signs and spaces, by graph. The tag of a person says the role.
const TAGS: &[(&str, &[&str])] = &[
    ("1", &["обозначение", "шифр", "шифрпроекта", "designation", "drawingno", "drawingnumber", "dwgno", "код", "code", "代号", "图号", "designacion", "clave", "รหัสแบบ", "เลขที่แบบ"]),
    ("2", &["объект", "наименованиеобъекта", "проект", "наименованиепроекта", "object", "project", "projectname", "工程名称", "proyecto", "obra", "โครงการ", "ชื่อโครงการ"]),
    ("3", &["здание", "наименованиездания", "building", "buildingname", "建筑名称", "edificio", "อาคาร", "ชื่ออาคาร"]),
    ("4", &["наименование", "наименованиелиста", "названиелиста", "наименованиечертежа", "sheettitle", "sheetname", "title", "drawingtitle", "图名", "plano", "titulo", "ชื่อแบบ", "ชื่อแผ่น"]),
    ("5", &["изделие", "наименованиеизделия", "product", "productname", "pieza"]),
    ("6", &["стадия", "stage", "phase", "阶段", "etapa", "ระยะ"]),
    ("7", &["лист", "номерлиста", "sheet", "sheetno", "sheetnumber", "张号", "hoja", "hojano", "แผ่นที่"]),
    ("8", &["листов", "всеголистов", "sheets", "sheetstotal", "totalsheets", "共几张", "hojas", "จำนวนแผ่น"]),
    ("9", &["организация", "компания", "фирма", "organisation", "organization", "company", "单位", "empresa", "บริษัท", "องค์กร"]),
    ("24", &["масса", "mass", "weight", "质量", "masa", "น้ำหนัก"]),
    ("25", &["масштаб", "scale", "比例", "escala", "มาตราส่วน"]),
    ("26", &["формат", "format", "papersize", "图幅", "formato", "ขนาดกระดาษ"]),
    ("27", &["заказчик", "customer", "client", "建设单位", "cliente", "ลูกค้า", "เจ้าของโครงการ"]),
];

fn plain(tag: &str) -> String {
    tag.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The graph of a tag: `None` for one that says nothing the program knows.
fn graph_of(tag: &str) -> Option<String> {
    let t = plain(tag);
    if let Some((g, _)) = TAGS.iter().find(|(_, names)| names.iter().any(|n| plain(n) == t)) {
        return Some((*g).to_string());
    }
    let digits: String = ["графа", "graph", "gr", "g", ""].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(&t).into();
    TAGS.iter().find(|(g, _)| *g == digits).map(|(g, _)| (*g).to_string())
}

/// A place for a signature, which is nobody's to fill in but the person's.
fn signature(plain: &str) -> bool {
    ["подп", "sign", "firma", "签字"].iter().any(|w| plain.contains(w)) && !plain.contains("designation")
}

/// What a person's attribute asks for: `Разраб`, `Разраб_дата`.
fn person_of(tag: &str, g: &Graphs) -> Option<String> {
    let t = plain(tag);
    let date = ["дата", "date", "fecha", "日期"].iter().any(|w| t.contains(w));
    if signature(&t) {
        return None;
    }
    let people = || g.iter().filter(|(k, _)| k.starts_with("10.")).map(|(k, role)| (k, plain(role)));
    let same = people().find(|(_, role)| {
        let stem: String = role.chars().take(4).collect();
        stem.chars().count() > 1 && t.starts_with(&stem)
    });
    // the title block of an office may be in another language than the sheets
    let work = |s: &str| ROLES.iter().position(|names| names.iter().any(|n| s.starts_with(n)));
    let found = same.or_else(|| work(&t).and_then(|w| people().find(|(_, role)| work(role) == Some(w))))?.0;
    g.get(&format!("{}{}", if date { "13" } else { "11" }, &found[2..])).cloned()
}

/// What the people of a title block do, by the beginnings of the words: who draws, who checks, who checks against the
/// standards, who answers for the project.
const ROLES: &[&[&str]] = &[
    &["разраб", "исполн", "чертил", "drawn", "drafted", "designed", "elabor", "dibuj", "设计", "制图", "เขียน"],
    &["провер", "checked", "reviewed", "revis", "校对", "审核", "ตรวจ"],
    &["нконтр", "нормоконтр", "stdcheck", "standards", "normas", "标准化", "มาตรฐาน"],
    &["гип", "главныйинженер", "chiefeng", "chiefengineer", "aprob", "审定", "อนุมัติ"],
];

/// A title block that was read from a file.
pub(crate) struct Own {
    doc: CadDocument,
    /// The block of the file that is the title block.
    block: String,
    /// Its box, in the units of the file.
    frame: Box4,
    /// Millimetres of the paper to a unit of the file.
    unit: f64,
}

fn bad(reason: &'static str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).param("stamp_file").into()
}

fn definitions<'a>(doc: &'a CadDocument, block: &str) -> Vec<&'a AttributeDefinition> {
    doc.entities_in_block(block).filter_map(|e| if let EntityType::AttributeDefinition(a) = e { Some(a) } else { None }).collect()
}

impl Own {
    pub fn read(doc: CadDocument) -> Result<Own, ApiErr> {
        // the block with the most attributes, or the file itself
        let blocks = doc.block_records.iter().map(|b| b.name.clone()).filter(|n| !n.to_lowercase().starts_with("*paper"));
        let most = blocks.map(|n| (definitions(&doc, &n).len(), n)).max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let Some((_, block)) = most.filter(|m| m.0 > 0) else {
            return Err(bad("stamp_no_attributes", "this drawing has no attributes: a title block needs one for each thing that is written into it"));
        };
        let unit = 1.0 / crate::linetypes::units_per_mm(doc.header.insertion_units);
        let mut own = Own { doc, block, frame: NOTHING, unit };
        own.frame = own.edges();
        let size = own.size();
        if !size.iter().all(|x| x.is_finite()) || !(30.0..=250.0).contains(&size[0]) || !(5.0..=200.0).contains(&size[1]) {
            if !size.iter().all(|x| x.is_finite()) {
                return Err(bad("stamp_size", "the title block of this drawing has attributes and no lines"));
            }
            let [w, h] = size.map(f64::round);
            return Err(bad("stamp_size", format!("the title block of this drawing is {w} x {h} mm: it has to be the block alone, without the frame of the sheet, in millimetres at 1:1")));
        }
        Ok(own)
    }

    /// The title block that a sheet of the program has in it already.
    pub fn of_sheet(doc: &CadDocument, scale: f64) -> Option<Own> {
        let insert = doc.entities_in_block(MODEL).find_map(|e| if let EntityType::Insert(i) = e { Some(i).filter(|i| i.block_name.starts_with("STAMP_")) } else { None })?;
        let unit = insert.x_scale() / scale;
        let mut own = Own { doc: doc.clone(), block: insert.block_name.clone(), frame: NOTHING, unit };
        own.frame = own.edges();
        Some(own).filter(|o| o.size().iter().all(|x| x.is_finite()))
    }

    /// The box of what is drawn in the block, without its attributes.
    fn edges(&self) -> Box4 {
        let mut frame = NOTHING;
        let drawn = self.doc.entities_in_block(&self.block).filter(|e| !matches!(e, EntityType::AttributeDefinition(_)));
        for p in &crate::scene_emit::build_scene_of(&self.doc, drawn, crate::scene_emit::MAX_PRIMS).prims {
            let b = crate::draw_ops::prim_bbox(p);
            frame = [frame[0].min(b[0]), frame[1].min(b[1]), frame[2].max(b[2]), frame[3].max(b[3])];
        }
        frame
    }

    /// Its size on the paper.
    pub fn size(&self) -> P2 {
        [(self.frame[2] - self.frame[0]) * self.unit, (self.frame[3] - self.frame[1]) * self.unit]
    }

    /// What the program will write into each attribute, and which of them it knows nothing of.
    pub fn tags(&self, g: &Graphs, said: &J) -> Vec<(String, String, Option<String>)> {
        let told = |tag: &str| said.as_object().into_iter().flatten().find(|(k, _)| k.eq_ignore_ascii_case(tag)).and_then(|(_, v)| v.as_str()).map(str::to_string);
        definitions(&self.doc, &self.block)
            .into_iter()
            .map(|a| {
                let value = told(&a.tag).or_else(|| graph_of(&a.tag).map(|n| g.get(&n).cloned().unwrap_or_default())).or_else(|| person_of(&a.tag, g));
                (a.tag.clone(), a.prompt.clone(), value)
            })
            .collect()
    }

    /// The attributes for the person: the tag, what it asks for and the graph it was taken for.
    pub fn about(&self) -> J {
        let tag = |a: &&AttributeDefinition| {
            let (graph, t) = (graph_of(&a.tag), plain(&a.tag));
            let person = signature(&t) || ROLES.iter().flat_map(|r| r.iter()).any(|n| t.starts_with(n));
            json!({"tag": a.tag, "prompt": a.prompt, "person": graph.is_none() && person, "graph": graph})
        };
        let tags: Vec<J> = definitions(&self.doc, &self.block).iter().map(tag).collect();
        json!({"size": self.size().map(|x| (x * 10.0).round() / 10.0), "tags": tags})
    }

    /// Puts the title block into the lower right corner of the frame; `at` is that corner in the drawing.
    pub fn draw(&self, s: &mut Sheet, at: P2, g: &Graphs, said: &J) -> Result<(), String> {
        let name = format!("STAMP_{}", &super::memory::sum(&format!("{:?} {:?}", self.frame, self.tags(&Graphs::new(), &J::Null)))[..6]);
        bring(&self.doc, &mut s.doc, &self.block, &name, 0)?;
        let k = self.unit * s.k;
        let base = [at[0] - self.frame[2] * k, at[1] - self.frame[1] * k];
        let put = |p: Vector3| Vector3::new(base[0] + p.x * k, base[1] + p.y * k, 0.0);
        let mut insert = Insert::new(name, Vector3::new(base[0], base[1], 0.0)).with_uniform_scale(k);
        insert.common.layer = FRAME.into();
        for (a, (_, _, value)) in definitions(&self.doc, &self.block).into_iter().zip(self.tags(g, said)) {
            if a.flags.constant {
                continue;
            }
            // what nobody has given stays empty, not the example of the file
            let mut t = AttributeEntity::from_definition(a, Some(value.unwrap_or_default()));
            t.insertion_point = put(a.insertion_point);
            t.alignment_point = put(a.alignment_point);
            t.height *= k;
            t.attdef_handle = Handle::NULL;
            if let Some(m) = t.embedded_mtext.as_mut() {
                m.insertion_point = put(m.insertion_point);
                m.height *= k;
                m.rectangle_width *= k;
            }
            insert.attributes.push(t);
        }
        let mut e = EntityType::Insert(insert);
        e.common_mut().handle = Handle::NULL;
        s.doc.add_entity(e).map_err(|e| e.to_string())?;
        let size = self.size();
        for p in [[at[0], at[1]], [at[0] - size[0] * s.k, at[1] + size[1] * s.k]] {
            super::place::grow(&mut s.frame, p);
        }
        Ok(())
    }
}

/// Copies a block of another drawing with what it is drawn with: its layers, linetypes, styles of letters and the blocks in
/// it. The base of the copy is the origin of the block's own coordinates.
pub(crate) fn bring(from: &CadDocument, to: &mut CadDocument, block: &str, name: &str, deep: usize) -> Result<(), String> {
    if to.block_records.contains(name) || deep > 8 {
        return Ok(());
    }
    let owner = to.allocate_handle();
    let mut record = BlockRecord::new(name);
    record.handle = owner;
    record.block_entity_handle = to.allocate_handle();
    record.block_end_handle = to.allocate_handle();
    to.block_records.add(record).map_err(|e| e.to_string())?;
    let list: Vec<EntityType> = from.entities_in_block(block).filter(|e| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::Viewport(_))).cloned().collect();
    for e in list {
        let mut e = crate::draw_ops::fresh_copy(&e);
        dress(from, to, &e);
        if let EntityType::Insert(i) = &mut e {
            let inner = format!("{name}_{}", i.block_name.trim_start_matches('*'));
            bring(from, to, &i.block_name.clone(), &inner, deep + 1)?;
            i.block_name = inner;
        }
        e.common_mut().owner_handle = owner;
        to.add_entity(e).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The title blocks of a time before that nothing in the drawing shows any more.
pub(crate) fn drop_unused(doc: &mut CadDocument) {
    let shown = |b: &str| -> Vec<String> { doc.entities_in_block(b).filter_map(|e| if let EntityType::Insert(i) = e { Some(i.block_name.clone()) } else { None }).collect() };
    let mut todo: Vec<String> = doc.block_records.iter().map(|b| b.name.clone()).filter(|n| !n.starts_with("STAMP_")).flat_map(|n| shown(&n)).collect();
    let mut used = std::collections::HashSet::new();
    while let Some(n) = todo.pop() {
        if n.starts_with("STAMP_") && used.insert(n.clone()) {
            todo.extend(shown(&n));
        }
    }
    let left: Vec<String> = doc.block_records.iter().map(|b| b.name.clone()).filter(|n| n.starts_with("STAMP_") && !used.contains(n)).collect();
    for name in left {
        let parts: Vec<Handle> = doc.entities_in_block(&name).map(|e| e.common().handle).collect();
        parts.into_iter().for_each(|h| _ = doc.remove_entity(h));
        doc.block_records.remove(&name);
    }
}

/// What an entity is drawn with, where the other drawing does not have it.
pub(crate) fn dress(from: &CadDocument, to: &mut CadDocument, e: &EntityType) {
    let line = |to: &mut CadDocument, name: &str| {
        if let Some(t) = from.line_types.get(name).filter(|_| !to.line_types.contains(name)) {
            let mut t = t.clone();
            t.handle = to.allocate_handle();
            let _ = to.line_types.add(t);
        }
    };
    let c = e.common();
    line(to, &c.linetype);
    if let Some(l) = from.layers.get(&c.layer).filter(|_| !to.layers.contains(&c.layer)) {
        let mut l = l.clone();
        line(to, &l.line_type);
        l.handle = to.allocate_handle();
        let _ = to.layers.add(l);
    }
    let style = match e {
        EntityType::Text(t) => Some(&t.style),
        EntityType::MText(t) => Some(&t.style),
        EntityType::AttributeDefinition(t) => Some(&t.text_style),
        _ => None,
    };
    if let Some(t) = style.and_then(|n| from.text_styles.get(n)).filter(|t| !to.text_styles.contains(&t.name)) {
        let mut t = t.clone();
        t.handle = to.allocate_handle();
        let _ = to.text_styles.add(t);
    }
    if let EntityType::Dimension(d) = e {
        if let Some(t) = from.dim_styles.get(&d.base().style_name).filter(|t| !to.dim_styles.contains(&t.name)) {
            let mut t = t.clone();
            t.handle = to.allocate_handle();
            let _ = to.dim_styles.add(t);
        }
    }
}

/// The attributes of the title block of a finished sheet: the graph of each and what it says.
pub(crate) fn written(i: &Insert) -> Vec<(String, Option<String>, String)> {
    i.attributes.iter().map(|a| (a.tag.clone(), graph_of(&a.tag), a.value.trim().to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_known_by_its_number_or_by_its_name() {
        for (tag, graph) in [("ОБОЗНАЧЕНИЕ", "1"), ("Sheet_No", "7"), ("ЛИСТОВ", "8"), ("ГРАФА_4", "4"), ("9", "9"), ("Наименование объекта", "2"), ("แผ่นที่", "7")] {
            assert_eq!(graph_of(tag).as_deref(), Some(graph), "{tag}");
        }
        assert_eq!((graph_of("ПРИМЕЧАНИЕ"), graph_of("11"), graph_of("")), (None, None, None));
        let g: Graphs = [("10.1", "Разраб."), ("11.1", "A"), ("13.1", "01.02.26"), ("10.5", "Н. контр."), ("11.5", "B")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        assert_eq!(person_of("РАЗРАБ_ФИО", &g).as_deref(), Some("A"));
        assert_eq!(person_of("РАЗРАБ_ДАТА", &g).as_deref(), Some("01.02.26"));
        assert_eq!(person_of("Н.КОНТР", &g).as_deref(), Some("B"));
        // a title block in another language than the sheets
        assert_eq!((person_of("DRAWN_BY", &g).as_deref(), person_of("Normas", &g).as_deref(), person_of("CHECKED", &g)), (Some("A"), Some("B"), None));
        // nobody signs for a person
        assert_eq!((person_of("РАЗРАБ_ПОДПИСЬ", &g), person_of("ГИП", &g)), (None, None));
    }
}
