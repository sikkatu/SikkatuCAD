// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What the format or the version of a file cannot take.
//!
//! The library refuses to write a drawing over a single record of another program that it cannot put into the format. A
//! drawing of a thousand lines must not be lost to one filter of layers, so such records are left out, and the reply
//! to a save names the entities among them ([`left_out`]):
//!  - a DWG takes a record that the library knows by name only as the bytes of a DWG of the same version, and a drawing
//!    that came from a DXF has none;
//!  - a DXF takes it as the text it had in a DXF, or as a proxy when it has a picture of its own.
//!
//! A drawing of R12 or older becomes a DWG of AutoCAD 2000 ([`OLDEST_DWG`]). The library is not finished with the DWG of
//! R12, other programs find a part of the objects in its files, and it has none of the older versions. A DXF older than
//! R12 has no version the library knows, and no program opens a file with the version `UNKNOWN`: it is written as one of
//! AutoCAD 2000 as well.
//!
//! Before R2004 there were no true colours and no names of colours: a true colour becomes the nearest one of the index
//! ([`crate::aci`]; the library would take the nearest by a table of its own, which is not AutoCAD's), a name goes.
use std::borrow::Cow;
use std::collections::HashSet;

use acadrust::document::CadDocument;
use acadrust::entities::{EntityCommon, EntityType, ExtendedEntityData};
use acadrust::objects::{BlockPropertiesTableValue as Value, DynamicBlockData, ObjectType};
use acadrust::types::{Color, DxfVersion, Handle};

use crate::aci;
use crate::cad_read::{entity_handles, record_handles};

/// The oldest version a DWG is written in.
const OLDEST_DWG: DxfVersion = DxfVersion::AC1015;

/// The version of the DWG that a drawing of this version becomes.
pub(crate) fn dwg_version(version: DxfVersion) -> DxfVersion {
    if version < DxfVersion::AC1012 {
        OLDEST_DWG
    } else {
        version
    }
}

/// The drawing as a file of this format can hold it.
pub(crate) fn fit(doc: &CadDocument, as_dwg: bool) -> Cow<'_, CadDocument> {
    let mut out = Cow::Borrowed(doc);
    if as_dwg && dwg_version(doc.version) != doc.version {
        out.to_mut().version = dwg_version(doc.version);
    }
    if !as_dwg && doc.version == DxfVersion::Unknown {
        out.to_mut().version = OLDEST_DWG;
    }
    leave_out(&mut out, as_dwg);
    if as_dwg {
        part_tables(&mut out);
    } else {
        whole_orders(&mut out);
        let lights = doc.entities().filter(|e| matches!(e, EntityType::Light(_))).map(|e| e.common().handle);
        for h in lights {
            if let Some(EntityType::Light(l)) = out.to_mut().get_entity_mut(h) {
                l.hotspot_angle = l.hotspot_angle.to_degrees();
                l.falloff_angle = l.falloff_angle.to_degrees();
            }
        }
    }
    if out.version < DxfVersion::AC1018 {
        plain_colours(&mut out);
    }
    out
}

/// Whether a DWG can take a record as it was in another one: only in the same version.
fn copied(doc: &CadDocument, bytes: &Option<Vec<u8>>, of: Option<DxfVersion>) -> bool {
    bytes.is_some() && of.is_none_or(|v| v == dwg_version(doc.version))
}

/// The entities that a file of this format cannot hold, with the names of their types.
pub(crate) fn left_out(doc: &CadDocument, as_dwg: bool) -> Vec<(Handle, String)> {
    let pictured = |c: &EntityCommon| c.graphic_data.as_ref().is_some_and(|g| !g.is_empty());
    let fits = |e: &EntityType| match e {
        EntityType::Unknown(u) if as_dwg => copied(doc, &u.raw_dwg_data, u.dwg_source_version),
        EntityType::Unknown(u) => u.raw_dxf_codes.is_some() || pictured(&u.common),
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Arch(a) if as_dwg => copied(doc, &a.raw_dwg_data, a.dwg_source_version),
            ExtendedEntityData::Arch(a) => a.raw_dxf_codes.is_some() || pictured(&x.common),
            ExtendedEntityData::Format(f) if as_dwg => copied(doc, &f.raw_dwg_data, f.raw_dwg_version),
            // REPEAT and ENDREP of the files before R9
            ExtendedEntityData::Legacy(_) => !as_dwg,
            _ => true,
        },
        _ => true,
    };
    let name = |e: &EntityType| match e {
        EntityType::Unknown(u) => u.dxf_name.clone(),
        EntityType::Extended(x) => x.class_name().to_string(),
        _ => e.as_entity().entity_type().to_string(),
    };
    doc.entities().filter(|e| !fits(e)).map(|e| (e.common().handle, name(e))).collect()
}

/// The objects without a shape (filters, networks of constraints ...) that a file of this format cannot hold.
fn objects_left_out(doc: &CadDocument, as_dwg: bool) -> HashSet<Handle> {
    let fits = |o: &ObjectType| match o {
        ObjectType::Unknown { raw_dwg_data, raw_dwg_version, .. } if as_dwg => copied(doc, raw_dwg_data, *raw_dwg_version),
        ObjectType::Unknown { raw_dxf_codes, .. } => raw_dxf_codes.is_some(),
        ObjectType::Arch(a) if as_dwg => copied(doc, &a.raw_dwg_data, a.raw_dwg_version),
        ObjectType::DynamicBlock(b) if as_dwg => match &b.data {
            DynamicBlockData::PropertiesTable(t) => t.fields.iter().all(|f| table_value_fits(f.code, &f.value)),
            _ => true,
        },
        _ => true,
    };
    doc.objects.iter().filter(|(_, o)| !fits(o)).map(|(h, _)| *h).collect()
}

/// Takes the records out of the drawing that a file of this format cannot hold.
fn leave_out(doc: &mut Cow<CadDocument>, as_dwg: bool) {
    let entities = left_out(doc, as_dwg);
    let objects = objects_left_out(doc, as_dwg);
    if entities.is_empty() && objects.is_empty() {
        return;
    }
    let doc = doc.to_mut();
    for (h, _) in entities {
        doc.remove_entity(h);
    }
    doc.objects.retain(|h, _| !objects.contains(h));
    for o in doc.objects.values_mut() {
        match o {
            ObjectType::Dictionary(d) => d.entries.retain(|(_, h)| !objects.contains(h)),
            ObjectType::DictionaryWithDefault(d) => d.entries.retain(|(_, h)| !objects.contains(h)),
            _ => {}
        }
    }
}

/// Names every object of a block in the table of its draw order. The table of another program names those that were moved,
/// and an object that it does not name stands by its own handle between them. The writer of a DXF gives the named ones new
/// numbers above all handles: whatever is not named would go under everything that is.
fn whole_orders(doc: &mut Cow<CadDocument>) {
    let orders = crate::scene_more::orders(doc);
    for (at, o) in doc.objects.iter().map(|(h, o)| (*h, o.clone())).filter(|(_, o)| matches!(o, ObjectType::SortEntitiesTable(_))).collect::<Vec<_>>() {
        let ObjectType::SortEntitiesTable(mut table) = o else { continue };
        let as_read = table.raw_dxf_codes.is_some() && table.raw_dxf_version == Some(doc.version);
        let Some(block) = doc.block_records.iter().find(|b| b.handle == table.block_owner_handle).filter(|_| !as_read && !table.is_empty()) else { continue };
        let list: Vec<&EntityType> = doc.entities_in_block(&block.name).collect();
        if list.iter().all(|e| table.contains(e.common().handle)) {
            continue;
        }
        let list: Vec<Handle> = crate::scene_more::in_order(&orders, Some(block.handle), list).iter().map(|e| e.common().handle).collect();
        let mut places = list.clone();
        places.sort_by_key(|h| h.value());
        for (h, place) in list.iter().zip(places) {
            table.add_entry(*h, place);
        }
        doc.to_mut().objects.insert(at, ObjectType::SortEntitiesTable(table));
    }
}

/// Gives every table a handle of its own. A DWG keeps a table as a record. A DXF that lacks some of the tables leaves
/// their usual handles to others: of two records with one handle only one gets into the file, and no program opens a
/// DWG without one of its tables.
fn part_tables(doc: &mut Cow<CadDocument>) {
    let mut taken = record_handles(doc);
    taken.extend(doc.entities().flat_map(entity_handles));
    taken.extend(doc.block_records.iter().flat_map(|b| [b.block_entity_handle, b.block_end_handle]));
    macro_rules! part {
        ($($table:ident $control:ident),+) => {$(
            let h = doc.$table.handle();
            if h.is_null() || !taken.insert(h) {
                let doc = doc.to_mut();
                let h = doc.allocate_handle();
                doc.$table.set_handle(h);
                doc.header.$control = h;
                taken.insert(h);
            }
        )+};
    }
    part!(
        block_records block_control_handle, layers layer_control_handle, text_styles style_control_handle,
        line_types linetype_control_handle, views view_control_handle, ucss ucs_control_handle,
        vports vport_control_handle, app_ids appid_control_handle, dim_styles dimstyle_control_handle,
        vx_table vpent_hdr_control_handle
    );
}

/// The kinds of values that a DWG has for the fields of a table of block properties.
fn table_value_fits(code: i32, value: &Value) -> bool {
    match value {
        Value::Integer(_) => (90..=99).contains(&code) || (170..=179).contains(&code),
        Value::Boolean(_) => (290..=299).contains(&code),
        Value::Real(_) => (140..=149).contains(&code),
        Value::Text(_) => (300..=309).contains(&code),
        Value::Handle(_) => (340..=349).contains(&code),
        _ => false,
    }
}

/// Takes the true colours and the names of colours out of the drawing.
fn plain_colours(doc: &mut Cow<CadDocument>) {
    let coloured: Vec<Handle> = doc
        .entities()
        .filter(|e| commons(e).any(|c| true_colour(&c.color) || has_colour_name(c)))
        .map(|e| e.common().handle)
        .collect();
    if coloured.is_empty() && !doc.layers.iter().any(|l| true_colour(&l.color)) {
        return;
    }
    let doc = doc.to_mut();
    for h in coloured {
        let Some(e) = doc.get_entity_mut(h) else { continue };
        if let EntityType::Insert(i) = e {
            i.attributes.iter_mut().for_each(|a| plain_colour(&mut a.common));
        }
        plain_colour(e.common_mut());
    }
    for l in doc.layers.iter_mut() {
        l.color = in_index(l.color);
    }
}

/// What an entity and the attributes of an insert have in common.
fn commons(e: &EntityType) -> impl Iterator<Item = &EntityCommon> {
    let attributes = if let EntityType::Insert(i) = e { i.attributes.as_slice() } else { &[] };
    std::iter::once(e.common()).chain(attributes.iter().map(|a| &a.common))
}

fn true_colour(c: &Color) -> bool {
    matches!(c, Color::Rgb { .. })
}

fn has_colour_name(c: &EntityCommon) -> bool {
    c.color_name.as_ref().is_some_and(|n| !n.is_empty()) || c.color_book_handle.is_some_and(|h| !h.is_null())
}

fn in_index(c: Color) -> Color {
    match aci::rgb(&c) {
        Some(rgb) if true_colour(&c) => Color::Index(aci::nearest(rgb)),
        _ => c,
    }
}

fn plain_colour(c: &mut EntityCommon) {
    c.color = in_index(c.color);
    c.color_name = None;
    c.color_book_handle = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::entities::{Light, Line, UnknownEntity};
    use acadrust::io::dwg::DwgWriter;
    use acadrust::io::dxf::DxfWriter;
    use acadrust::types::LineWeight;

    /// The drawing as a file of this format, read again.
    fn again(doc: &CadDocument, as_dwg: bool) -> CadDocument {
        let fitted = fit(doc, as_dwg);
        let path = std::env::temp_dir().join(format!("cadbridge_fit_{}_{:?}", std::process::id(), std::thread::current().id()));
        if as_dwg {
            DwgWriter::write_to_file(&path, &fitted).unwrap();
        } else {
            DxfWriter::new(&fitted).write_to_file(&path).unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        crate::read_cad_bytes(bytes, as_dwg).unwrap()
    }

    #[test]
    fn a_shape_of_another_program_without_a_picture_does_not_stop_a_save() {
        let mut doc = CadDocument::new();
        doc.add_entity(EntityType::Line(Line::new())).unwrap();
        doc.add_entity(EntityType::Unknown(UnknownEntity::new("SKT_THING"))).unwrap();
        for as_dwg in [true, false] {
            let names: Vec<String> = left_out(&doc, as_dwg).into_iter().map(|(_, name)| name).collect();
            assert_eq!(names, ["SKT_THING"]);
            assert_eq!(again(&doc, as_dwg).entities().filter(|e| matches!(e, EntityType::Line(_))).count(), 1);
        }
    }

    #[test]
    fn every_table_of_a_dwg_has_a_handle_of_its_own() {
        let mut doc = CadDocument::new();
        // as in a DXF without a table of applications
        doc.app_ids.set_handle(doc.layers.handle());
        doc.header.appid_control_handle = doc.layers.handle();
        let out = fit(&doc, true);
        let all = [
            out.block_records.handle(), out.layers.handle(), out.text_styles.handle(), out.line_types.handle(), out.views.handle(),
            out.ucss.handle(), out.vports.handle(), out.app_ids.handle(), out.dim_styles.handle(), out.vx_table.handle(),
        ];
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len(), "{all:?}");
        assert_eq!(out.header.appid_control_handle, out.app_ids.handle());
    }

    #[test]
    fn a_drawing_older_than_r12_gets_a_version_other_programs_know() {
        let old = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1006\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n11\n5.0\n21\n5.0\n0\nENDSEC\n0\nEOF\n";
        let doc = crate::read_cad_bytes(old.as_bytes().to_vec(), false).unwrap();
        let back = again(&doc, false);
        assert_eq!(back.version, DxfVersion::AC1015);
        assert_eq!(back.entities().count(), 1);
    }

    #[test]
    fn a_drawing_of_r14_has_no_line_weights() {
        let mut doc = CadDocument::with_version(DxfVersion::AC1014);
        doc.add_entity(EntityType::Line(Line::new())).unwrap();
        let back = again(&doc, true);
        assert_eq!(back.version, DxfVersion::AC1014);
        let line = back.entities().find(|e| matches!(e, EntityType::Line(_))).unwrap();
        assert_eq!(line.common().line_weight, LineWeight::ByLayer);
        assert!(back.layers.iter().all(|l| l.line_weight == LineWeight::Default));
    }

    #[test]
    fn the_angles_of_a_light_are_the_same_in_both_formats() {
        let mut doc = CadDocument::new();
        let mut light = Light::new();
        (light.light_type, light.hotspot_angle, light.falloff_angle) = (3, 0.5, 0.75);
        doc.add_entity(EntityType::Light(Box::new(light))).unwrap();
        for as_dwg in [true, false] {
            let back = again(&doc, as_dwg);
            let light = back.entities().find_map(|e| if let EntityType::Light(l) = e { Some(l) } else { None }).unwrap();
            assert!((light.hotspot_angle - 0.5).abs() < 1e-9 && (light.falloff_angle - 0.75).abs() < 1e-9, "{light:?}");
        }
        let mut text = Vec::new();
        DxfWriter::new(&fit(&doc, false)).write_to_writer(&mut text).unwrap();
        assert!(String::from_utf8_lossy(&text).contains("28.64788975654"), "degrees in a DXF");
    }
}
