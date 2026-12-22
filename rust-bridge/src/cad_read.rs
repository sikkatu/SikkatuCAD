// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Reading a DWG or a DXF from memory.
//!
//! A drawing that did not arrive whole, or that a bad card spoiled, is refused with words a person understands
//! ([`DAMAGED`]). The library alone would open many of them as an empty sheet, or with a part of the objects gone:
//!  - a DWG of R2004 or later ends with a copy of its own header, and the header says where that copy stands; a file
//!    that was cut is shorter, and one whose tail never came has zeros there;
//!  - a DWG of R13 to 2000 gives the place of each of its sections and a sum for every page of the object map and for
//!    every object, which nothing else compares ([`linear_is_whole`]);
//!  - the pages of R2004 and later have sums that the library compares and reports ([`found_damage`]), those of R2007
//!    it does not ([`r2007_is_whole`]), and it reads on without the bodies of solids ([`paged_is_whole`]);
//!  - a DXF ends with `EOF`.
//!
//! A drawing that is whole but holds a record the library cannot read still opens, without that record.
use std::collections::{BTreeSet, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use acadrust::document::CadDocument;
use acadrust::entities::{EntityCommon, EntityType};
use acadrust::error::DxfError;
use acadrust::io::dwg::checksum::apply_magic_sequence;
use acadrust::io::dwg::crc::{crc16, dwg_ac21_page_checksum, CRC16_SEED};
use acadrust::io::dwg::dwg_reader::DwgFileHeaderInfo;
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use acadrust::io::dxf::{DxfReader, DxfReaderConfiguration};
use acadrust::io::read::{ReadOutcome, ReadStats};
use acadrust::objects::ObjectType;
use acadrust::tables::{Layer, Table, TableEntry};
use acadrust::types::{Color, DxfVersion, Handle, LineWeight};

/// A drawing that is not whole. The app says it in the language of the person (`CoreMessages.kt`).
pub(crate) const DAMAGED: &str = "the file is damaged or was not downloaded completely";
/// A drawing that asks for a password.
const LOCKED: &str = "the drawing is protected with a password";

/// Parse a DWG or DXF from memory.
pub(crate) fn read(bytes: Vec<u8>, is_dwg: bool) -> Result<CadDocument, String> {
    if is_dwg {
        read_dwg(&bytes)
    } else {
        read_dxf(bytes)
    }
}

// --------------------------------------------------------------------------------------------------------- DWG

fn read_dwg(bytes: &[u8]) -> Result<CadDocument, String> {
    look_over(bytes)?;
    let first = match dwg(bytes, false) {
        Ok(got) if found_damage(&got.stats) => return Err(DAMAGED.into()),
        Ok(got) => return Ok(with_line_weights(got.document)),
        Err(DxfError::UnsupportedVersion(v)) => {
            return Err(format!("a DWG of version {v} is not supported: save it as a newer DWG or as DXF"))
        }
        // a drawing with a password was refused above: here the mark of a section is spoiled
        Err(DxfError::Decryption(_)) => return Err(DAMAGED.into()),
        Err(e) => e,
    };
    // one record that does not read stops the strict reading: the other way leaves it out and goes on
    match dwg(bytes, true) {
        Ok(got) if found_damage(&got.stats) => Err(DAMAGED.into()),
        Ok(got) if got.stats.has_usable_drawing_data() => Ok(with_line_weights(got.document)),
        _ => Err(format!("dwg: {first}")),
    }
}

fn dwg(bytes: &[u8], failsafe: bool) -> Result<ReadOutcome, DxfError> {
    dwg_reader(bytes, failsafe).read_with_stats()
}

fn dwg_reader(bytes: &[u8], failsafe: bool) -> DwgReader<Cursor<&[u8]>> {
    let mut options = if failsafe { DwgReadOptions::failsafe() } else { DwgReadOptions::default() };
    // The sizes of the sections come from the file: a damaged one may ask for terabytes. The drawings at hand unpack to
    // less than five times their size (a small one to a fixed 0.3 MB); a blank picture pasted into one shrinks more.
    options.max_decompressed_bytes = Some(bytes.len().saturating_mul(32).saturating_add(256 << 20));
    DwgReader::from_stream_with_options(Cursor::new(bytes), options)
}

/// R13 and R14 have no line weights. The library gives a zero instead, the thinnest line there is: it is by layer, and
/// the layer has the default one.
fn with_line_weights(mut doc: CadDocument) -> CadDocument {
    if matches!(doc.version, DxfVersion::AC1012 | DxfVersion::AC1014) {
        for e in doc.entities_mut() {
            e.common_mut().line_weight = LineWeight::ByLayer;
            match e {
                EntityType::Insert(i) => i.attributes.iter_mut().for_each(|a| a.common.line_weight = LineWeight::ByLayer),
                EntityType::PolyfaceMesh(m) => m.faces.iter_mut().for_each(|f| f.common.line_weight = LineWeight::ByLayer),
                _ => {}
            }
        }
        doc.layers.iter_mut().for_each(|l| l.line_weight = LineWeight::Default);
    }
    doc
}

/// What the library met while it read: a page whose sum is wrong, a section it could not take out, or no objects at
/// all. Records that it could not decode are not damage by themselves: the sums of the file vouch for them.
fn found_damage(stats: &ReadStats) -> bool {
    const CODES: [&str; 5] = [
        "checksum-mismatch",
        "section-page-skipped",
        "section-read-truncated",
        "file-header-read-failed",
        "legacy-read-failed",
    ];
    !stats.record_stream_read
        || stats.diagnostics.iter().any(|d| CODES.contains(&d.code.as_str()) || d.code.ends_with("-extract-failed"))
}

/// Whether a DWG has all that it says it has, and asks for no password. A file whose marks are not understood here
/// passes: the reader then says what is wrong with it.
fn look_over(b: &[u8]) -> Result<(), &'static str> {
    let whole = match b.get(..6) {
        Some(b"AC1012" | b"AC1014" | b"AC1015") => linear_is_whole(b),
        Some(b"AC1018" | b"AC1024" | b"AC1027" | b"AC1032") => paged_is_whole(b)?,
        Some(b"AC1021") => r2007_is_whole(b)?,
        _ => true,
    };
    if whole {
        Ok(())
    } else {
        Err(DAMAGED)
    }
}

/// A drawing with a password has a section that says how it was locked, and the sections of its data are unreadable.
fn has_password(info: &DwgFileHeaderInfo) -> bool {
    info.section_descriptors.iter().any(|s| s.name == "AcDb:Security")
}

/// The copy of the header that ends a file came to its last bytes (a header does not end in zeros): room that was made
/// for a download and never filled does not count.
fn copy_is_there(b: &[u8], at: u64, len: usize) -> bool {
    let copy = usize::try_from(at).ok().and_then(|at| b.get(at..at.checked_add(len)?));
    copy.is_some_and(|c| c.iter().rev().take(8).any(|x| *x != 0))
}

/// R2004, 2010, 2013, 2018: 0x6C masked bytes at 0x80, repeated at the end; the place of the copy is their field 0x34.
/// Since 2013 the bodies of solids lie in a section of their own; when it is lost the library only makes a note.
fn paged_is_whole(b: &[u8]) -> Result<bool, &'static str> {
    const LEN: usize = 0x6C;
    const BODIES: &str = "AcDb:AcDsPrototype_1b";
    let Some(header) = b.get(0x80..0x80 + LEN) else { return Ok(false) };
    if !b.ends_with(header) {
        let mut plain = header.to_vec();
        apply_magic_sequence(&mut plain);
        let at = u64::from_le_bytes(plain[0x34..0x3C].try_into().unwrap_or_default());
        if plain.starts_with(b"AcFssFcAJMB") && at != 0 && !copy_is_there(b, at, LEN) {
            return Ok(false);
        }
    }
    let mut reader = dwg_reader(b, false);
    let Ok(info) = reader.read_file_header() else { return Ok(true) };
    if has_password(&info) {
        return Err(LOCKED);
    }
    Ok(!info.section_descriptors.iter().any(|s| s.name == BODIES) || reader.get_section_buffer(BODIES, &info).is_ok())
}

/// R2007: 0x400 bytes at 0x80, repeated at the end; they hold the size of the file. Every page of a section has a sum
/// of its unpacked bytes.
fn r2007_is_whole(b: &[u8]) -> Result<bool, &'static str> {
    const LEN: usize = 0x400;
    let Some(header) = b.get(0x80..0x80 + LEN) else { return Ok(false) };
    let mut reader = dwg_reader(b, false);
    let Ok(info) = reader.read_file_header() else { return Ok(true) };
    if !b.ends_with(header) {
        let size = info.ac21_metadata.as_ref().map_or(0, |m| m.file_size);
        if size > LEN as u64 && !copy_is_there(b, size - LEN as u64, LEN) {
            return Ok(false);
        }
    }
    if has_password(&info) {
        return Err(LOCKED);
    }
    let mut sums = Sums::default();
    for name in ["AcDb:Header", "AcDb:Classes", "AcDb:Handles", "AcDb:AcDbObjects"] {
        let Some(section) = info.section_descriptors.iter().find(|s| s.name == name) else { continue };
        let Ok(data) = reader.get_section_buffer(name, &info) else { return Ok(false) };
        for page in &section.pages {
            let from = page.offset as usize;
            let bytes = data.get(from..from.saturating_add(page.decompressed_size as usize));
            sums.count(bytes.is_some_and(|x| u64::from(dwg_ac21_page_checksum(0, x)) == page.checksum));
        }
    }
    Ok(sums.agree())
}

/// Sums compared so far. A program that writes none, or counts them in a way of its own, has none that fits: such a
/// file is not judged by them.
#[derive(Default)]
struct Sums {
    good: usize,
    bad: usize,
}

impl Sums {
    fn count(&mut self, fits: bool) {
        if fits {
            self.good += 1;
        } else {
            self.bad += 1;
        }
    }
    fn agree(&self) -> bool {
        self.bad == 0 || self.good == 0
    }
}

fn u16_le(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 2).map(|x| usize::from(u16::from_le_bytes([x[0], x[1]])))
}

fn u32_le(b: &[u8], at: usize) -> Option<usize> {
    Some(u16_le(b, at)? | u16_le(b, at + 2)? << 16)
}

/// The bytes `from .. to` have the sum that stands right behind them.
fn sum_fits(b: &[u8], from: usize, to: usize) -> bool {
    match (b.get(from..to), u16_le(b, to)) {
        (Some(data), Some(sum)) => usize::from(crc16(CRC16_SEED, data)) == sum,
        _ => false,
    }
}

/// R13, R14 and 2000 lie flat in the file: a table at 0x15 gives the place and the size of each section, and the
/// header variables, the classes, every page of the object map and every object have a CRC-16 behind them.
fn linear_is_whole(b: &[u8]) -> bool {
    const TABLE: usize = 0x15;
    let Some(count) = u32_le(b, TABLE) else { return false };
    if count == 0 || count > 32 {
        return true;
    }
    let mut sums = Sums::default();
    let mut map = None;
    for i in 0..count {
        let row = TABLE + 4 + i * 9;
        let (Some(number), Some(at), Some(size)) = (b.get(row), u32_le(b, row + 1), u32_le(b, row + 5)) else {
            return false;
        };
        if at + size > b.len() {
            return false;
        }
        match number {
            // header variables and classes: a sentinel of 16 bytes, the size, the data, the sum
            0 | 1 if size > 0 => {
                let from = at + 16;
                sums.count(u32_le(b, from).is_some_and(|n| sum_fits(b, from, from + 4 + n)));
            }
            2 => map = Some((at, size)),
            _ => {}
        }
    }
    map.is_none_or(|(at, size)| walk_objects(b, &b[at..at + size], &mut sums)) && sums.agree()
}

/// Walks the object map (pages of handle and offset pairs, the last one empty) and the objects that it names.
/// `false` when the map breaks off.
fn walk_objects(b: &[u8], map: &[u8], sums: &mut Sums) -> bool {
    let mut at = 0;
    loop {
        // the size of a page counts its own two bytes and not the sum; both numbers are big-endian
        let big = |i: usize| map.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]]));
        let Some(size) = big(at).map(usize::from).filter(|s| *s >= 2) else { return false };
        let end = at + size;
        let (Some(whole), Some(sum)) = (map.get(at..end), big(end)) else { return false };
        sums.count(crc16(CRC16_SEED, whole) == sum);
        if size == 2 {
            return true;
        }
        let page = &whole[2..];
        let (mut i, mut place) = (0, 0i64);
        while i < page.len() {
            let Some((step, next)) = skip_number(page, i).and_then(|n| signed_number(page, n)) else { return false };
            (place, i) = (place.wrapping_add(step), next);
            sums.count(usize::try_from(place).is_ok_and(|p| object_sum_fits(b, p)));
        }
        at = end + 2;
    }
}

/// An object: its size in 15-bit groups, the data, the sum of both.
fn object_sum_fits(b: &[u8], at: usize) -> bool {
    let Some(low) = u16_le(b, at) else { return false };
    let (size, data) = if low & 0x8000 == 0 {
        (low, at + 2)
    } else {
        let Some(high) = u16_le(b, at + 2) else { return false };
        (low & 0x7FFF | high << 15, at + 4)
    };
    sum_fits(b, at, data + size)
}

/// The index behind a number of 7-bit groups (the step of the handle, which is not needed here).
fn skip_number(b: &[u8], mut i: usize) -> Option<usize> {
    while b.get(i)? & 0x80 != 0 {
        i += 1;
    }
    Some(i + 1)
}

/// A number of 7-bit groups whose last byte has the sign in bit 6, and the index behind it.
fn signed_number(b: &[u8], mut i: usize) -> Option<(i64, usize)> {
    let (mut v, mut shift) = (0i64, 0);
    loop {
        let x = i64::from(*b.get(i)?);
        i += 1;
        if shift > 56 {
            return None;
        }
        if x & 0x80 == 0 {
            v |= (x & 0x3F) << shift;
            return Some((if x & 0x40 == 0 { v } else { -v }, i));
        }
        v |= (x & 0x7F) << shift;
        shift += 7;
    }
}

// --------------------------------------------------------------------------------------------------------- DXF

/// The bytes of a DXF, read more than once without a copy (the reader keeps its source).
#[derive(Clone)]
struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn read_dxf(bytes: Vec<u8>) -> Result<CadDocument, String> {
    // nothing came, or only the room for it was made
    if bytes.iter().take(64).all(|b| *b == 0) {
        return Err(DAMAGED.into());
    }
    // D0: BOM / UTF-16 text DXF -> plain UTF-8 before acadrust sees it.
    let bytes = Shared(Arc::new(crate::normalize_dxf_bytes(bytes)));
    let first = match dxf(&bytes, false) {
        Ok(got) if has_twins(&got.document) => {
            let bytes = Shared(Arc::new(renumbered(bytes.as_ref())));
            let doc = dxf(&bytes, false).map_or(got.document, |again| again.document);
            return Ok(completed(doc, bytes.as_ref()));
        }
        Ok(got) => return Ok(completed(got.document, bytes.as_ref())),
        Err(e) => e,
    };
    if breaks_off(bytes.as_ref()) {
        return Err(DAMAGED.into());
    }
    // a kind of record that the library does not know yet: the other way of reading leaves it out and goes on
    if matches!(first, DxfError::NotImplemented(_)) {
        if let Ok(got) = dxf(&bytes, true) {
            if got.stats.stream_completed && got.stats.has_usable_drawing_data() {
                return Ok(completed(got.document, bytes.as_ref()));
            }
        }
    }
    Err(format!("dxf: {first}"))
}

fn dxf(bytes: &Shared, failsafe: bool) -> Result<ReadOutcome, DxfError> {
    let config = DxfReaderConfiguration { failsafe, ..Default::default() };
    DxfReader::from_reader(Cursor::new(bytes.clone()))?.with_configuration(config).read_with_stats()
}

/// It starts like a DXF, text or binary, and the `EOF` that closes one is not there.
fn breaks_off(b: &[u8]) -> bool {
    let head = &b[..b.len().min(4096)];
    let dxf = head.starts_with(b"AutoCAD Binary DXF") || head.windows(7).any(|w| w == b"SECTION");
    let end = b.iter().rposition(|x| !matches!(x, 0 | 0x1A) && !x.is_ascii_whitespace()).map_or(0, |i| i + 1);
    dxf && !b[..end].ends_with(b"EOF")
}

/// Whether an entity has the handle of another record. Some programs write such files: the library then shows one entity
/// in the place of both, and only one of the records gets into a DWG.
fn has_twins(doc: &CadDocument) -> bool {
    let mut seen = record_handles(doc);
    doc.entities().any(|e| entity_handles(e).any(|h| !h.is_null() && !seen.insert(h)))
}

/// The handles of the records in the tables and of the objects.
pub(crate) fn record_handles(doc: &CadDocument) -> HashSet<Handle> {
    fn of<T: TableEntry>(t: &Table<T>) -> impl Iterator<Item = Handle> + '_ {
        t.iter().map(|r| r.handle())
    }
    let mut all: HashSet<Handle> = HashSet::with_capacity(doc.objects.len() + doc.entities().count());
    all.extend(doc.objects.keys());
    all.extend(of(&doc.layers).chain(of(&doc.line_types)).chain(of(&doc.text_styles)).chain(of(&doc.dim_styles)));
    all.extend(of(&doc.block_records).chain(of(&doc.app_ids)).chain(of(&doc.views)).chain(of(&doc.vports)).chain(of(&doc.ucss)));
    all
}

/// The handle of an entity and those of the attributes of an insert.
pub(crate) fn entity_handles(e: &EntityType) -> impl Iterator<Item = Handle> + '_ {
    let attributes = if let EntityType::Insert(i) = e { i.attributes.as_slice() } else { &[] };
    std::iter::once(e.common().handle).chain(attributes.iter().map(|a| a.common.handle))
}

/// The text of a DXF in which every entity that had the handle of another record has one of its own.
fn renumbered(b: &[u8]) -> Vec<u8> {
    // each line without the blanks around it, and where it starts
    let mut at = 0;
    let mut lines = std::iter::from_fn(|| {
        let rest = b.get(at..).filter(|r| !r.is_empty())?;
        let raw = rest.split(|x| *x == b'\n').next()?;
        let start = at + raw.len() - raw.trim_ascii_start().len();
        at += raw.len() + 1;
        Some((start, raw.trim_ascii()))
    });
    let pairs = std::iter::from_fn(|| Some((lines.next()?.1, lines.next()?)));
    // the handles of the entities, where they stand, and those of all other records
    let (mut entities, mut taken): (Vec<(usize, usize, u64)>, HashSet<u64>) = (Vec::new(), HashSet::new());
    let mut last = 0;
    let (mut section, mut record, mut found): (&[u8], &[u8], bool) = (b"", b"", false);
    for (code, (start, value)) in pairs {
        match code {
            b"0" => (record, found) = (value, false),
            b"2" if record == b"SECTION" => section = value,
            b"5" | b"105" if !found => {
                // a DIMSTYLE has its handle in group 105, and the name of an arrow in group 5
                let Some(n) = std::str::from_utf8(value).ok().and_then(|t| u64::from_str_radix(t, 16).ok()) else { continue };
                if record == b"DIMSTYLE" && code == b"5" {
                    continue;
                }
                found = true;
                last = last.max(n);
                match section {
                    b"HEADER" => {} // the seed: the next handle to give, not one in use
                    b"ENTITIES" | b"BLOCKS" if !matches!(record, b"BLOCK" | b"ENDBLK") => entities.push((start, value.len(), n)),
                    _ => {
                        taken.insert(n);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::with_capacity(b.len() + 64);
    let mut done = 0;
    for (start, len, n) in entities {
        if !taken.insert(n) {
            last += 1;
            out.extend_from_slice(&b[done..start]);
            out.extend_from_slice(format!("{last:X}").as_bytes());
            done = start + len;
        }
    }
    out.extend_from_slice(&b[done..]);
    out
}

/// What the library drops from a DXF, or leaves for the program to add.
fn completed(doc: CadDocument, bytes: &[u8]) -> CadDocument {
    let mut doc = with_model_space(doc, bytes);
    // no program opens a DWG that has a block without a name
    if doc.block_records.contains("") {
        let name = (1..).map(|n| format!("*U{n}")).find(|n| !doc.block_records.contains(n)).unwrap_or_default();
        let _ = doc.block_records.rename("", name);
    }
    add_layers(&mut doc);
    doc.entities_mut().for_each(mend);
    doc
}

/// An entity may name a layer that the table does not have. AutoCAD makes it, white and with full lines. A DWG refers to
/// the record of a layer: without one the entity would come to layer 0.
fn add_layers(doc: &mut CadDocument) {
    let mut named: BTreeSet<&str> = BTreeSet::new();
    for e in doc.entities() {
        named.insert(&e.common().layer);
        if let EntityType::Insert(i) = e {
            named.extend(i.attributes.iter().map(|a| a.common.layer.as_str()));
        }
    }
    let missing: Vec<String> = named.iter().filter(|n| !n.is_empty() && !doc.layers.contains(n)).map(|n| n.to_string()).collect();
    for name in missing {
        // the names of layers know no case: of two that differ in it the first one stays
        let _ = doc.layers.add(Layer::new(name));
    }
}

fn mend(e: &mut EntityType) {
    // Where the entity lies, in the terms of a DWG: "in the block that is its owner". For the model and for the current
    // sheet a DWG has marks of their own, and the writer finds the right one when nothing is said here.
    if e.common().entity_mode == Some(0) {
        e.common_mut().entity_mode = None;
    }
    match e {
        // The library takes no layer over for the faces of a polyface mesh, and keeps their colour where a DWG is not
        // written from. A face without a colour has the one of the mesh.
        EntityType::PolyfaceMesh(m) => {
            let EntityCommon { layer, color, linetype, linetype_scale, line_weight, .. } = &m.common;
            let dress = |c: &mut EntityCommon, own: Option<Color>| {
                c.layer.clone_from(layer);
                c.color = own.unwrap_or(*color);
                c.linetype.clone_from(linetype);
                c.linetype_scale = *linetype_scale;
                c.line_weight = *line_weight;
            };
            m.vertices.iter_mut().for_each(|v| dress(&mut v.common, None));
            m.faces.iter_mut().for_each(|f| dress(&mut f.common, f.color));
        }
        // Before R2004 the colour of a light has the group of its version (90), and the library takes it for that: a
        // DWG would say that the light is of a version that no program knows.
        // Its angles are degrees in a DXF and radians in a DWG, and the library passes the numbers on as they are: here
        // they are radians, and `cad_write` turns them back for a DXF.
        EntityType::Light(l) => {
            if l.class_version as u32 >> 24 == 0xC3 {
                l.light_color = Color::from_index((l.class_version & 0xFF) as i16);
                l.class_version = 1;
            }
            l.hotspot_angle = l.hotspot_angle.to_radians();
            l.falloff_angle = l.falloff_angle.to_radians();
        }
        _ => {}
    }
}

/// Some converters lose the name of the model space: its record is called `*U`, and the library, which goes by the
/// name, makes an empty model space beside it. In a DXF the ENTITIES section is the model space (and the current
/// sheet) by definition, so the record that its first entity off the sheets names as the owner gets the name back.
fn with_model_space(mut doc: CadDocument, bytes: &[u8]) -> CadDocument {
    if doc.model_space_entities().next().is_some() || doc.entities().next().is_none() {
        return doc;
    }
    let Some(owner) = owner_in_entities(bytes) else { return doc };
    let empty = doc.header.model_space_block_handle;
    let found = doc.block_records.iter().find(|b| b.handle == owner && b.handle != empty);
    let Some(name) = found.filter(|b| !b.is_paper_space() && !b.entity_handles.is_empty()).map(|b| b.name.clone()) else {
        return doc;
    };
    let Some(made) = doc.block_records.remove("*Model_Space") else { return doc };
    doc.remove_entity(made.block_entity_handle);
    doc.remove_entity(made.block_end_handle);
    // the name is free, so this cannot fail
    let _ = doc.block_records.rename(&name, made.name.clone());
    let mut begin = Handle::NULL;
    if let Some(record) = doc.block_records.get_mut(&made.name) {
        record.layout = made.layout;
        record.flags = made.flags;
        begin = record.block_entity_handle;
    }
    if let Some(EntityType::Block(b)) = doc.get_entity_mut(begin) {
        b.name = made.name;
    }
    if let Some(ObjectType::Layout(l)) = doc.objects.get_mut(&made.layout) {
        l.block_record = owner;
    }
    doc.header.model_space_block_handle = owner;
    doc
}

/// The owner (group 330) of the first entity in the ENTITIES section that is not on a sheet. Text DXF only.
fn owner_in_entities(bytes: &[u8]) -> Option<Handle> {
    let mut lines = bytes.split(|b| *b == b'\n').map(|l| l.trim_ascii());
    let mut pairs = std::iter::from_fn(|| Some((lines.next()?, lines.next()?)));
    let mut section = false;
    // up to the section
    loop {
        match pairs.next()? {
            (b"0", b"SECTION") => section = true,
            (b"2", b"ENTITIES") if section => break,
            _ => section = false,
        }
    }
    let (mut owner, mut sheet, mut group, mut body) = (None, false, false, false);
    for (code, value) in pairs {
        match (code, value) {
            (b"0", what) => {
                if let Some(h) = owner.take().filter(|_| !sheet) {
                    return Some(h);
                }
                if what == b"ENDSEC" {
                    return None;
                }
                (sheet, group, body) = (false, false, false);
            }
            (b"102", v) => group = v.starts_with(b"{"),
            // the owner stands before the first subclass and outside of the {...} lists of reactors and dictionaries
            (b"330", v) if !group && !body => {
                owner = std::str::from_utf8(v).ok().and_then(|t| u64::from_str_radix(t, 16).ok()).map(Handle::new);
            }
            (b"100", _) => body = true,
            (b"67", v) => sheet = v != b"0",
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_with_a_password_is_told_by_its_section() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/roundtrip/Point.dwg");
        let bytes = std::fs::read(file).unwrap();
        let mut info = dwg_reader(&bytes, false).read_file_header().unwrap();
        assert!(!has_password(&info));
        let mut lock = info.section_descriptors[0].clone();
        lock.name = "AcDb:Security".into();
        info.section_descriptors.push(lock);
        assert!(has_password(&info));
    }
}
