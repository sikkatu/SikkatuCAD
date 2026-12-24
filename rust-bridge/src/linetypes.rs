// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Linetypes of a drawing: the standard set a person can pick, the patterns the canvas draws, and the op
//! `linetypes` that lists both for a picker.
//!
//! A pattern is a list of lengths in drawing units: positive is a dash, negative a gap, zero a dot (the DXF
//! convention). The standard set below follows the common AutoCAD metric file (lengths in millimetres); when a
//! person picks one that the drawing does not have yet, [`ensure_linetype`] adds it with the lengths converted to
//! the units of the drawing, so the dashes have a sensible size in any CAD program.
use acadrust::document::CadDocument;
use acadrust::tables::{LineType, LineTypeElement};
use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;

/// A standard linetype: name, description (the usual picture in text) and the pattern in millimetres.
pub const STANDARD: &[(&str, &str, &[f64])] = &[
    ("DASHED", "Dashed __ __ __ __", &[12.7, -6.35]),
    ("DASHED2", "Dashed (.5x) _ _ _ _", &[6.35, -3.175]),
    ("DASHEDX2", "Dashed (2x) ____  ____", &[25.4, -12.7]),
    ("HIDDEN", "Hidden __ __ __ __", &[6.35, -3.175]),
    ("HIDDEN2", "Hidden (.5x) _ _ _ _", &[3.175, -1.5875]),
    ("HIDDENX2", "Hidden (2x) ____  ____", &[12.7, -6.35]),
    ("CENTER", "Center ____ _ ____ _", &[31.75, -6.35, 6.35, -6.35]),
    ("CENTER2", "Center (.5x) __ _ __ _", &[19.05, -3.175, 3.175, -3.175]),
    ("CENTERX2", "Center (2x) ________ __ ________", &[63.5, -12.7, 12.7, -12.7]),
    ("PHANTOM", "Phantom ______ _ _ ______", &[31.75, -6.35, 6.35, -6.35, 6.35, -6.35]),
    ("PHANTOM2", "Phantom (.5x) ___ _ _ ___", &[15.875, -3.175, 3.175, -3.175, 3.175, -3.175]),
    ("PHANTOMX2", "Phantom (2x) ____________ __ __", &[63.5, -12.7, 12.7, -12.7, 12.7, -12.7]),
    ("DOT", "Dot . . . . . .", &[0.0, -6.35]),
    ("DOT2", "Dot (.5x) ........", &[0.0, -3.175]),
    ("DOTX2", "Dot (2x) .  .  .  .", &[0.0, -12.7]),
    ("DASHDOT", "Dash dot __ . __ . __", &[12.7, -6.35, 0.0, -6.35]),
    ("DASHDOT2", "Dash dot (.5x) _ . _ . _", &[6.35, -3.175, 0.0, -3.175]),
    ("DASHDOTX2", "Dash dot (2x) ____  .  ____", &[25.4, -12.7, 0.0, -12.7]),
    ("DIVIDE", "Divide ____ . . ____ . .", &[12.7, -6.35, 0.0, -6.35, 0.0, -6.35]),
    ("DIVIDE2", "Divide (.5x) __ . . __ . .", &[6.35, -3.175, 0.0, -3.175, 0.0, -3.175]),
    ("DIVIDEX2", "Divide (2x) ________ .  . ____", &[25.4, -12.7, 0.0, -12.7, 0.0, -12.7]),
    ("BORDER", "Border __ __ . __ __ .", &[12.7, -6.35, 12.7, -6.35, 0.0, -6.35]),
    ("BORDER2", "Border (.5x) _ _ . _ _ .", &[6.35, -3.175, 6.35, -3.175, 0.0, -3.175]),
    ("BORDERX2", "Border (2x) ____ ____ .", &[25.4, -12.7, 25.4, -12.7, 0.0, -12.7]),
];

/// How many drawing units one millimetre is, by the `$INSUNITS` code. A drawing without units counts as millimetres.
pub(crate) fn units_per_mm(code: i16) -> f64 {
    match code {
        1 => 1.0 / 25.4,
        2 => 1.0 / 304.8,
        3 => 1.0 / 1_609_344.0,
        5 => 0.1,
        6 => 0.001,
        7 => 1e-6,
        10 => 1.0 / 914.4,
        14 => 0.01,
        15 => 0.0001,
        16 => 0.00001,
        _ => 1.0,
    }
}

fn find<'a>(doc: &'a CadDocument, name: &str) -> Option<&'a LineType> {
    doc.line_types.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

fn is_by(name: &str) -> bool {
    name.is_empty() || name.eq_ignore_ascii_case("bylayer") || name.eq_ignore_ascii_case("byblock")
}

fn standard(name: &str) -> Option<&'static (&'static str, &'static str, &'static [f64])> {
    STANDARD.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name))
}

/// The name a linetype is stored under in the drawing, after making sure the drawing has it: a name the drawing
/// has (any letter case), or a standard one that is added now. Anything else is `bad_args`.
pub(crate) fn ensure_linetype(doc: &mut CadDocument, name: &str) -> Result<String, ApiErr> {
    if let Some(t) = find(doc, name) {
        return Ok(t.name.clone());
    }
    if name.eq_ignore_ascii_case("continuous") {
        let mut lt = LineType::continuous();
        lt.handle = doc.allocate_handle(); // 1.3.5 (А1): not 0 in the file
        doc.line_types
            .add(lt)
            .map_err(|m| ("edit_failed".to_string(), format!("cannot create linetype Continuous: {m}")))?;
        return Ok("Continuous".to_string());
    }
    let Some((std_name, desc, mm)) = standard(name) else {
        return Err(("bad_args".to_string(), format!("no linetype {name} in this drawing and it is not a standard one (see linetypes)")));
    };
    let k = units_per_mm(doc.header.insertion_units);
    let mut lt = LineType::new(*std_name);
    lt.description = (*desc).to_string();
    let mut total = 0.0;
    for &l in mm.iter() {
        let v = l * k;
        total += v.abs();
        lt.add_element(if l > 0.0 {
            LineTypeElement::dash(v)
        } else if l < 0.0 {
            LineTypeElement::space(-v)
        } else {
            LineTypeElement::dot()
        });
    }
    lt.pattern_length = total;
    lt.handle = doc.allocate_handle(); // 1.3.5 (А1)
    doc.line_types
        .add(lt)
        .map_err(|m| ("edit_failed".to_string(), format!("cannot create linetype {std_name}: {m}")))?;
    Ok((*std_name).to_string())
}

/// The pattern of a linetype of the drawing in drawing units, or `None` for a solid line (an unknown name, a
/// pattern without any length, "by layer" and "by block" included: the caller resolves those first).
pub(crate) fn pattern_of(doc: &CadDocument, name: &str) -> Option<Vec<f64>> {
    if is_by(name) {
        return None;
    }
    let t = find(doc, name)?;
    let p: Vec<f64> = t.elements.iter().map(|e| e.length).collect();
    (p.iter().map(|x| x.abs()).sum::<f64>() > 0.0).then_some(p)
}

fn entry(name: &str, description: &str, pattern: &[f64], in_drawing: bool) -> Value {
    json!({"name": name, "description": description, "pattern": pattern, "in_drawing": in_drawing})
}

/// The op `linetypes`: `{drawing: [...], standard: [...]}`. `drawing` are the linetypes the drawing has (a solid
/// line has an empty pattern); `standard` are the ones of the standard set that it does not have yet, with the
/// pattern in the units of the drawing as they would be added. Every entry is `{name, description, pattern,
/// in_drawing}`.
pub(crate) fn linetypes_op(doc: &CadDocument) -> Value {
    let drawing: Vec<Value> = doc
        .line_types
        .iter()
        .filter(|t| !is_by(&t.name))
        .map(|t| {
            let p: Vec<f64> = t.elements.iter().map(|e| e.length).collect();
            entry(&t.name, &t.description, &p, true)
        })
        .collect();
    let k = units_per_mm(doc.header.insertion_units);
    let standard: Vec<Value> = STANDARD
        .iter()
        .filter(|(n, _, _)| find(doc, n).is_none())
        .map(|(n, d, mm)| {
            let p: Vec<f64> = mm.iter().map(|l| l * k).collect();
            entry(n, d, &p, false)
        })
        .collect();
    json!({"drawing": drawing, "standard": standard})
}
