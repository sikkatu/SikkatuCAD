// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The words of the attributes that a block reference shows: the mark of an axis, the fields of a title block, the
//! number of a door. The scene draws them as the texts they look like.
use acadrust::entities::{
    AttributeDefinition, AttributeEntity, EntityCommon, EntityType, HorizontalAlignment, Insert, MText, Text,
    TextHorizontalAlignment, TextVerticalAlignment, VerticalAlignment,
};
use acadrust::types::{Color, LineWeight, Vector3};

use crate::scene_src::SrcMeta;

/// The values that a reference shows, each with what the scene calls it. They stand where the reference does, not in
/// the coordinates of its block.
pub(crate) fn of_insert(insert: &Insert) -> Vec<(EntityType, SrcMeta)> {
    let shown = insert.attributes.iter().filter(|a| !a.flags.invisible && !a.common.invisible);
    shown.filter_map(|a| Some((words(&a.into(), &insert.common)?, source(&a.common)))).collect()
}

/// The value of a constant attribute: the definition itself shows it in every reference.
pub(crate) fn constant(a: &AttributeDefinition, insert: &Insert) -> Option<(EntityType, SrcMeta)> {
    if !a.flags.constant || a.flags.invisible || a.common.invisible {
        return None;
    }
    Some((words(&a.into(), &insert.common)?, source(&a.common)))
}

fn source(c: &EntityCommon) -> SrcMeta {
    SrcMeta { h: format!("{:X}", c.handle.value()), g: None, ty: "ATTRIB".into() }
}

/// What an attribute and its definition have in common.
struct Words<'a> {
    common: &'a EntityCommon,
    value: &'a str,
    at: Vector3,
    second: Vector3,
    height: f64,
    rotation: f64,
    width_factor: f64,
    style: &'a str,
    across: HorizontalAlignment,
    up: VerticalAlignment,
    normal: Vector3,
    rows: Option<&'a MText>,
}

macro_rules! words_from {
    ($kind:ident $value:ident) => {
        impl<'a> From<&'a $kind> for Words<'a> {
            fn from(a: &'a $kind) -> Self {
                Words {
                    common: &a.common,
                    value: &a.$value,
                    at: a.insertion_point,
                    second: a.alignment_point,
                    height: a.height,
                    rotation: a.rotation,
                    width_factor: a.width_factor,
                    style: &a.text_style,
                    across: a.horizontal_alignment,
                    up: a.vertical_alignment,
                    normal: a.normal,
                    rows: a.embedded_mtext.as_deref(),
                }
            }
        }
    };
}
words_from!(AttributeEntity value);
words_from!(AttributeDefinition default_value);

/// The text that an attribute looks like; `None` for one without letters. What is "by block" is by the reference.
fn words(a: &Words, reference: &EntityCommon) -> Option<EntityType> {
    let mut e = match a.rows {
        Some(rows) if !rows.value.trim().is_empty() => EntityType::MText(Box::new(rows.clone())),
        _ if a.value.trim().is_empty() => return None,
        _ => EntityType::Text(Text {
            value: a.value.to_string(),
            insertion_point: a.at,
            alignment_point: Some(a.second).filter(|p| *p != Vector3::ZERO),
            height: a.height,
            rotation: a.rotation,
            width_factor: a.width_factor,
            style: a.style.to_string(),
            horizontal_alignment: match a.across {
                HorizontalAlignment::Left => TextHorizontalAlignment::Left,
                HorizontalAlignment::Center => TextHorizontalAlignment::Center,
                HorizontalAlignment::Right => TextHorizontalAlignment::Right,
                HorizontalAlignment::Aligned => TextHorizontalAlignment::Aligned,
                HorizontalAlignment::Middle => TextHorizontalAlignment::Middle,
                HorizontalAlignment::Fit => TextHorizontalAlignment::Fit,
            },
            vertical_alignment: match a.up {
                VerticalAlignment::Baseline => TextVerticalAlignment::Baseline,
                VerticalAlignment::Bottom => TextVerticalAlignment::Bottom,
                VerticalAlignment::Middle => TextVerticalAlignment::Middle,
                VerticalAlignment::Top => TextVerticalAlignment::Top,
            },
            normal: a.normal,
            ..Text::new()
        }),
    };
    *e.common_mut() = a.common.clone();
    by_reference(e.common_mut(), reference);
    Some(e)
}

/// Gives a part the colour, the linetype and the weight of the reference where it says "by block".
pub(crate) fn by_reference(part: &mut EntityCommon, reference: &EntityCommon) {
    if part.color == Color::ByBlock {
        part.color = reference.color;
    }
    if part.linetype.eq_ignore_ascii_case("byblock") {
        part.linetype.clone_from(&reference.linetype);
    }
    if part.line_weight == LineWeight::ByBlock {
        part.line_weight = reference.line_weight;
    }
}
