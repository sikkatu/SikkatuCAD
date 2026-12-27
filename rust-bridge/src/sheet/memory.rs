// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What a sheet remembers: the model it was made of, what was asked for, and every object that the program drew.
//!
//! So the program can tell its own work from that of a person. When the model has changed, the sheet is drawn again and
//! what the person did stays: what was added is added, what was deleted is not drawn again, and what was changed keeps the
//! change as long as the model has the thing unchanged. Whether the model has changed is not asked of the clock: the sheet
//! is drawn once more and compared object by object, so that an edit elsewhere in the house does not make it old.
//!
//! The memory is a record of the drawing (`SIKKATU_SHEET` in its dictionary). Programs that keep the records of others keep
//! it; where it is lost the sheet cannot be brought up to date, and the program says so.

use std::collections::{BTreeMap, HashMap, HashSet};

use acadrust::entities::{Dimension, EntityType};
use acadrust::objects::{ObjectType, XRecord, XRecordEntry, XRecordValue};
use acadrust::types::{Handle, Vector3};
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::place::{Box4, P2};
use crate::refusal::Refusal;
use crate::view::ApiErr;

const KEY: &str = "SIKKATU_SHEET";
/// The longest text of a record that every version of the format takes.
const PIECE: usize = 240;

/// Eight bytes that belong to a text, as letters.
pub(crate) fn sum(s: &str) -> String {
    let h = s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{h:016x}")
}

/// Where the parts of a sheet lie: things of the view go with the view, things of the paper with its lower right corner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lie {
    /// The views: what each is known by, its box in the drawing and where its origin is put.
    pub views: Vec<(String, Box4, P2)>,
    pub corner: P2,
}

impl Lie {
    fn of(v: &J) -> Lie {
        let n = |v: &J, k: &str, i: usize| v[k][i].as_f64().unwrap_or(0.0);
        let one = |v: &J| (v["of"].as_str().unwrap_or("").to_string(), [0, 1, 2, 3].map(|i| n(v, "view", i)), [n(v, "shift", 0), n(v, "shift", 1)]);
        let views = v["views"].as_array().map_or_else(|| vec![one(v)], |a| a.iter().map(one).collect());
        Lie { views, corner: [n(v, "corner", 0), n(v, "corner", 1)] }
    }

    /// The view that something here belongs to. The words of a dimension may be what the box of the view ends with, and the last
    /// digit of a number is not the same when it was written and read again: the edge is a thousandth of a millimetre wide.
    fn part(&self, at: P2) -> Option<&(String, Box4, P2)> {
        const EDGE: f64 = 0.001;
        self.views.iter().find(|(_, v, _)| at[0] >= v[0] - EDGE && at[0] <= v[2] + EDGE && at[1] >= v[1] - EDGE && at[1] <= v[3] + EDGE)
    }

    /// The origin of the part that something here belongs to.
    fn origin(&self, at: P2) -> P2 {
        self.part(at).map_or(self.corner, |v| v.2)
    }

    /// Where things that lie there have gone in another version of the sheet: with their view, or with the corner of the paper.
    fn moved(&self, at: P2, to: &Lie) -> P2 {
        let with = self.part(at).and_then(|p| Some((p.2, to.views.iter().find(|v| v.0 == p.0)?.2)));
        let (a, b) = with.unwrap_or((self.corner, to.corner));
        [b[0] - a[0], b[1] - a[1]]
    }
}

/// The middle of an entity.
fn middle(e: &EntityType) -> P2 {
    let b = match e {
        EntityType::Dimension(d) => return [d.base().text_middle_point.x, d.base().text_middle_point.y],
        _ => e.as_entity().bounding_box(),
    };
    [(b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0]
}

/// What an entity looks like, from the origin of its part of the sheet, as a short text. Two hundredths of a millimetre are
/// no difference; the numbers are cut where no drawing has one, so that a file that was read again says the same.
fn looks(e: &EntityType, lie: &Lie) -> String {
    let o = lie.origin(middle(e));
    let r = |x: f64| ((x + 0.001_23) * 50.0).round() as i64;
    let p = |v: Vector3| format!("{},{};", r(v.x - o[0]), r(v.y - o[1]));
    let turn = |a: f64| (a.to_degrees() * 100.0 + 0.123).round() as i64;
    let mut s = format!("{}|{}|", e.as_entity().entity_type(), e.common().layer);
    match e {
        EntityType::Line(l) => s += &(p(l.start) + &p(l.end)),
        EntityType::Circle(c) => s += &format!("{}{}", p(c.center), r(c.radius)),
        EntityType::Arc(a) => s += &format!("{}{} {} {}", p(a.center), r(a.radius), turn(a.start_angle), turn(a.end_angle)),
        EntityType::LwPolyline(l) => l.vertices.iter().for_each(|v| s += &format!("{},{},{};", r(v.location.x - o[0]), r(v.location.y - o[1]), (v.bulge * 1e4).round())),
        EntityType::Text(t) => s += &format!("{}{} {} {}", p(t.insertion_point), r(t.height), turn(t.rotation), t.value),
        EntityType::Dimension(d) => {
            let b = d.base();
            if let Dimension::Linear(l) = &**d {
                s += &(p(l.first_point) + &p(l.second_point) + &p(l.definition_point));
            }
            s += &format!("{} {}", b.style_name, b.text_override().unwrap_or_default());
            if b.text_user_positioned {
                s += &p(b.text_middle_point);
            }
        }
        EntityType::Hatch(h) => {
            use acadrust::entities::BoundaryEdge as E;
            for path in &h.paths {
                for e in &path.edges {
                    match e {
                        E::Polyline(l) => l.vertices.iter().for_each(|v| s += &format!("{},{};", r(v.x - o[0]), r(v.y - o[1]))),
                        E::Line(l) => s += &format!("{},{};", r(l.start.x - o[0]), r(l.start.y - o[1])),
                        _ => s += "?",
                    }
                }
                s.push('/');
            }
        }
        EntityType::Insert(i) => {
            s += &format!("{} {}{} {}", i.block_name, p(i.insert_point), r(i.x_scale()), turn(i.rotation));
            i.attributes.iter().for_each(|a| s += &format!("|{}={}", a.tag, a.value));
        }
        _ => s += &crate::draw_ops::geom_of(e).unwrap_or_default().to_string(),
    }
    s
}

/// The entities of the model space in the order of the file.
fn model(doc: &CadDocument) -> Vec<&EntityType> {
    doc.entities_in_block("*Model_Space").collect()
}

/// What a sheet remembers.
pub(crate) struct Memory {
    pub about: J,
    own: HashMap<Handle, String>,
}

/// Writes the memory into a sheet that is finished: `about` is what it is of, `lie` where its parts are.
pub(crate) fn remember(doc: &mut CadDocument, about: &J) {
    crate::assign_missing_handles(doc);
    let lie = Lie::of(&about["lie"]);
    let own: Vec<String> = model(doc).iter().map(|e| format!("{:X}:{}", e.common().handle.value(), &sum(&looks(e, &lie))[..10])).collect();
    let mut said: Vec<String> = pieces(&about.to_string());
    said.insert(0, "1".into());
    said.push("own".into());
    let mut row = String::new();
    for o in own {
        if row.len() + o.len() + 1 > PIECE {
            said.push(std::mem::take(&mut row));
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row += &o;
    }
    said.push(row);
    let root = doc.header.named_objects_dict_handle;
    let old = match doc.objects.get(&root) {
        Some(ObjectType::Dictionary(d)) => d.get(KEY),
        _ => None,
    };
    let handle = old.unwrap_or_else(|| doc.allocate_handle());
    let mut record = XRecord::new();
    record.handle = handle;
    record.owner = root;
    record.entries = said.into_iter().map(|t| XRecordEntry::string(1, t)).collect();
    doc.objects.insert(handle, ObjectType::XRecord(record));
    if old.is_none() {
        if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&root) {
            d.add_entry(KEY, handle);
        }
    }
}

/// A text cut where a letter ends.
fn pieces(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for c in s.chars() {
        if out.last().is_some_and(|l| l.len() + c.len_utf8() > PIECE) {
            out.push(String::new());
        }
        out.last_mut().expect("one at least").push(c);
    }
    out
}

/// The memory of a drawing that is a sheet of this program.
pub(crate) fn recall(doc: &CadDocument) -> Option<Memory> {
    let ObjectType::Dictionary(d) = doc.objects.get(&doc.header.named_objects_dict_handle)? else { return None };
    let ObjectType::XRecord(x) = doc.objects.get(&d.get(KEY)?)? else { return None };
    let said: Vec<&str> = x.entries.iter().filter_map(|e| if let XRecordValue::String(s) = &e.value { Some(s.as_str()) } else { None }).collect();
    let end = said.iter().position(|s| *s == "own")?;
    let about: J = serde_json::from_str(&said.get(1..end)?.concat()).ok()?;
    let own = said[end + 1..].iter().flat_map(|s| s.split(' ')).filter_map(|t| {
        let (h, sum) = t.split_once(':')?;
        Some((Handle::from(u64::from_str_radix(h, 16).ok()?), sum.to_string()))
    });
    Some(Memory { about, own: own.collect() })
}

/// What a person has done to a sheet since the program drew it.
pub(crate) struct Hand {
    /// Added by the person.
    pub added: Vec<Handle>,
    /// Drawn by the program and changed since: which, and what it was.
    pub changed: Vec<(Handle, String)>,
    /// What was deleted.
    pub gone: Vec<String>,
    /// Drawn by the program and as it was.
    pub own: Vec<(Handle, String)>,
}

pub(crate) fn hand(doc: &CadDocument, m: &Memory) -> Hand {
    let lie = Lie::of(&m.about["lie"]);
    let mut out = Hand { added: Vec::new(), changed: Vec::new(), gone: Vec::new(), own: Vec::new() };
    let mut seen = HashSet::new();
    for e in model(doc) {
        let h = e.common().handle;
        match m.own.get(&h) {
            None => out.added.push(h),
            Some(was) => {
                seen.insert(h);
                let list = if sum(&looks(e, &lie))[..10] == **was { &mut out.own } else { &mut out.changed };
                list.push((h, was.clone()));
            }
        }
    }
    let mut gone: Vec<(&Handle, &String)> = m.own.iter().filter(|(h, _)| !seen.contains(h)).collect();
    gone.sort();
    out.gone = gone.into_iter().map(|x| x.1.clone()).collect();
    out
}

/// The words of entities, for a person who wants to know what has changed.
fn words(e: &EntityType) -> Option<String> {
    match e {
        EntityType::Text(t) => Some(t.value.clone()),
        EntityType::MText(t) => Some(t.value.clone()),
        EntityType::Dimension(d) => Some(format!("{:.0}", d.base().actual_measurement)),
        _ => None,
    }
}

/// The old sheet with the drawing of the new one in it, and what has become of the work of the person. The new sheet is
/// finished but has no memory yet; `about` is what it is of.
pub(crate) fn renewed(old: &CadDocument, new: &CadDocument, about: &J) -> Result<(CadDocument, J), ApiErr> {
    let Some(m) = recall(old) else {
        return Err(Refusal::bad("sheet_no_memory", "this drawing does not remember that the program made it: another program has saved it without that record").into());
    };
    let (was, lie) = (Lie::of(&m.about["lie"]), Lie::of(&about["lie"]));
    let hand = hand(old, &m);
    // how many of the new objects are the old ones
    let mut fresh: Vec<(String, &EntityType)> = model(new).into_iter().map(|e| (sum(&looks(e, &lie))[..10].to_string(), e)).collect();
    let count = |it: &mut dyn Iterator<Item = &String>| it.fold(BTreeMap::<String, i64>::new(), |mut m, s| {
        *m.entry(s.clone()).or_insert(0) += 1;
        m
    });
    let before = count(&mut m.own.values());
    let after = count(&mut fresh.iter().map(|x| &x.0));
    let more = |a: &BTreeMap<String, i64>, b: &BTreeMap<String, i64>| a.iter().map(|(k, n)| (n - b.get(k).copied().unwrap_or(0)).max(0)).sum::<i64>();
    let (lost, come) = (more(&before, &after), more(&after, &before));
    let mut told: Vec<Vec<String>> = vec![Vec::new(), Vec::new()];
    let texts = |list: Vec<(&String, &EntityType)>, other: &BTreeMap<String, i64>| -> Vec<String> {
        let mut out: Vec<String> = list.into_iter().filter(|(k, _)| !other.contains_key(*k)).filter_map(|(_, e)| words(e)).collect();
        out.sort();
        out.dedup();
        out
    };
    told[0] = texts(hand.own.iter().chain(&hand.changed).filter_map(|(h, k)| Some((k, old.get_entity(*h)?))).collect(), &after);
    told[1] = texts(fresh.iter().map(|x| (&x.0, x.1)).collect(), &before);
    let same: HashSet<String> = told[0].iter().filter(|t| told[1].contains(t)).cloned().collect();
    told.iter_mut().for_each(|l| l.retain(|t| !same.contains(t)));

    // what the person changed or deleted, as long as the model has it as it was
    let (mut kept, mut doubtful, mut dropped) = (Vec::new(), Vec::new(), Vec::new());
    for (h, was) in &hand.changed {
        let Some(e) = old.get_entity(*h) else { continue };
        if let Some(i) = fresh.iter().position(|x| x.0 == *was) {
            fresh.remove(i);
            kept.push(*h);
        } else if matches!(e, EntityType::Text(_) | EntityType::MText(_) | EntityType::Insert(_)) {
            // the words of a person are not thrown away: somebody has to look at them
            kept.push(*h);
            doubtful.push(json!({"text": words(e), "at": middle(e)}));
        } else {
            dropped.push(*h);
        }
    }
    let mut deleted = 0;
    for was in &hand.gone {
        if let Some(i) = fresh.iter().position(|x| x.0 == *was) {
            fresh.remove(i);
            deleted += 1;
        }
    }

    let mut out = old.clone();
    let mut hers: Vec<EntityType> = Vec::new();
    for h in model(old).iter().map(|e| e.common().handle).filter(|h| hand.added.contains(h) || kept.contains(h)) {
        if let Some(mut e) = out.remove_entity(h) {
            let at = middle(&e);
            let d = was.moved(at, &lie);
            e.as_entity_mut().translate(Vector3::new(d[0], d[1], 0.0));
            hers.push(e);
        }
    }
    for h in hand.own.iter().map(|x| x.0).chain(dropped.iter().copied()) {
        // the picture of a dimension goes with it
        if let Some(EntityType::Dimension(d)) = out.remove_entity(h) {
            let name = d.base().block_name.clone();
            if name.starts_with("*D") {
                let parts: Vec<Handle> = out.entities_in_block(&name).map(|e| e.common().handle).collect();
                parts.into_iter().for_each(|p| _ = out.remove_entity(p));
                out.block_records.remove(&name);
            }
        }
    }
    // the library leaves the numbers of removed entities in the lists of their blocks: what comes back would be there twice
    let here: HashSet<Handle> = out.entities().map(|e| e.common().handle).collect();
    for b in out.block_records.iter_mut() {
        b.entity_handles.retain(|h| here.contains(h));
    }
    // the scale may be another one now
    for t in new.dim_styles.iter().filter(|t| t.name.starts_with("SKT")) {
        if let Some(o) = out.dim_styles.get_mut(&t.name) {
            o.dimscale = t.dimscale;
        }
    }
    for t in new.line_types.iter().filter(|t| t.name.starts_with("SKT")) {
        if let Some(o) = out.line_types.get_mut(&t.name) {
            o.elements.clone_from(&t.elements);
            o.pattern_length = t.pattern_length;
        }
    }
    let mut drawn = Vec::new();
    for (_, e) in fresh {
        super::own::dress(new, &mut out, e);
        let mut e = e.clone();
        if let EntityType::Insert(i) = &e {
            super::own::bring(new, &mut out, &i.block_name, &i.block_name, 0).map_err(|m| ("internal".to_string(), m))?;
        }
        if let EntityType::Dimension(d) = &mut e {
            d.base_mut().block_name.clear();
        }
        let c = e.common_mut();
        (c.handle, c.owner_handle) = (Handle::NULL, Handle::NULL);
        drawn.push(out.add_entity(e).map_err(|m| ("internal".to_string(), m.to_string()))?);
    }
    for e in hers {
        out.add_entity(e).map_err(|m| ("internal".to_string(), m.to_string()))?;
    }
    super::own::drop_unused(&mut out);
    crate::dim_build::add_blocks(&mut out);
    remember(&mut out, about);
    // the memory is of what the program drew: the work of the person is not in it, and what was changed is still a change
    if let Some(root) = Some(out.header.named_objects_dict_handle) {
        let keep: HashSet<Handle> = drawn.into_iter().collect();
        let handle = match out.objects.get(&root) {
            Some(ObjectType::Dictionary(d)) => d.get(KEY),
            _ => None,
        };
        let again: Vec<(Handle, String)> = hand.changed.iter().filter(|(h, _)| kept.contains(h)).cloned().collect();
        // a deleted thing is remembered by a handle that nothing has
        let gone: Vec<String> = hand.gone.iter().filter(|w| after.contains_key(*w)).cloned().collect();
        if let Some(ObjectType::XRecord(x)) = handle.and_then(|h| out.objects.get_mut(&h)) {
            let mut mine = false;
            for t in &mut x.entries {
                let XRecordValue::String(s) = &mut t.value else { continue };
                if mine {
                    *s = s.split(' ').filter(|t| t.split_once(':').and_then(|(h, _)| u64::from_str_radix(h, 16).ok()).is_some_and(|h| keep.contains(&Handle::from(h)))).collect::<Vec<_>>().join(" ");
                }
                mine |= s == "own";
            }
            for (h, w) in again {
                x.entries.push(XRecordEntry::string(1, format!("{:X}:{w}", h.value())));
            }
            for (i, w) in gone.iter().enumerate() {
                x.entries.push(XRecordEntry::string(1, format!("{:X}:{w}", GONE + i as u64)));
            }
        }
    }
    let report = json!({
        "state": if lost + come == 0 { "same" } else { "changed" },
        "differs": lost.max(come),
        "words_before": told[0].iter().take(20).collect::<Vec<_>>(), "words_now": told[1].iter().take(20).collect::<Vec<_>>(),
        "by_hand": {"added": hand.added.len(), "changed": kept.len() - doubtful.len(), "deleted": deleted, "dropped": dropped.len(), "doubtful": doubtful},
    });
    Ok((out, report))
}

/// Handles that no drawing reaches, for things that were deleted.
const GONE: u64 = 0x00F0_0000_0000;

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet with two views: what a person has put beside one of them goes with that one, and what stands on the paper with
    /// the corner of the paper.
    #[test]
    fn what_stands_beside_a_view_goes_with_it() {
        let lie = |second: P2, corner: P2| {
            let views = json!([{"of": "a:0", "view": [0.0, 0.0, 10.0, 10.0], "shift": [1.0, 1.0]}, {"of": "b:0", "view": [second[0], second[1], second[0] + 10.0, second[1] + 10.0], "shift": second}]);
            Lie::of(&json!({"corner": corner, "views": views}))
        };
        let (was, now) = (lie([20.0, 0.0], [100.0, 0.0]), lie([20.0, 30.0], [140.0, 0.0]));
        assert_eq!(was.moved([25.0, 5.0], &now), [0.0, 30.0]);
        assert_eq!(was.moved([5.0, 5.0], &now), [0.0, 0.0]);
        assert_eq!(was.moved([60.0, 5.0], &now), [40.0, 0.0]);
        // sheets of before have one view
        let one = Lie::of(&json!({"corner": [100.0, 0.0], "shift": [3.0, 4.0], "view": [0.0, 0.0, 50.0, 50.0]}));
        assert_eq!((one.origin([10.0, 10.0]), one.origin([60.0, 10.0])), ([3.0, 4.0], [100.0, 0.0]));
    }
}
