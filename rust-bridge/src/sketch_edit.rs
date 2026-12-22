// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Edits of a house sketch (`sketch.rs`) that keep together what belongs together.
//!
//! A room is an outline; its name, its doors and windows and its stair are objects of their own beside it. Moved alone,
//! the outline loses them: Sikkatu then reads a room without a name and doors on no wall.
//!  - `move`, `rotate`, `mirror`, `clone` and `delete` of a room with `"with_parts": true` take its parts along
//!    ([`with_parts`]);
//!  - `sketch_name` names a room, whether it had a name or not ([`op_name`]);
//!  - `sketch_copy_storey` makes a storey from another one ([`op_copy_storey`]).
use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::types::Handle;
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Map, Value};

use crate::edit::cad_edit;
use crate::ifc_doc::ifc_edit::Touched;
use crate::sketch::{self, bad, err, inside, layer, pole, read_doc, split_layer, Label, Opening, Outline, Read, P};
use crate::sketch::{DOOR, KINDS, LABEL, MAX_STOREY, OPENING_REACH_MM, ROOM, WINDOW};
use crate::view::ApiErr;

/// A door or a window may be turned from the side it is on by about ten degrees (the sine of that).
const ALONG: f64 = 0.17;
/// How far to both sides of a door the rooms behind it are looked for, millimetres: past a thick wall.
const BEHIND_MM: f64 = 500.0;

fn handle(h: &str) -> Handle {
    Handle::from(u64::from_str_radix(h, 16).unwrap_or(0))
}

fn middle(o: &Opening) -> P {
    [(o.a[0] + o.b[0]) / 2.0, (o.a[1] + o.b[1]) / 2.0]
}

/// Whether `p` stands before a side of the outline, not past its ends, at most `reach` from it. With a direction the
/// side must run that way too: the window round the corner of a neighbour is not one of this room.
fn on_side(p: P, way: Option<P>, room: &Outline, reach: f64) -> bool {
    let n = room.pts.len();
    (0..n).any(|i| {
        let (a, b) = (room.pts[i], room.pts[(i + 1) % n]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        if l <= 0.0 {
            return false;
        }
        let q = [p[0] - a[0], p[1] - a[1]];
        let t = (q[0] * d[0] + q[1] * d[1]) / (l * l);
        let off = (q[0] * d[1] - q[1] * d[0]).abs() / l;
        let along = way.is_none_or(|w| (w[0] * d[1] - w[1] * d[0]).abs() <= ALONG * l * w[0].hypot(w[1]));
        (0.0..=1.0).contains(&t) && off <= reach && along
    })
}

fn has_opening(room: &Outline, o: &Opening, reach: f64) -> bool {
    room.storey == o.storey && on_side(middle(o), Some([o.b[0] - o.a[0], o.b[1] - o.a[1]]), room, reach)
}

/// Whether the name `l` is that of `room`. Of rooms that lie one over another (one was just put over its neighbour, a
/// closet is drawn inside a hall) it is that of the one in whose middle it stands.
fn has_label(r: &Read, room: &Outline, l: &Label) -> bool {
    if l.storey != room.storey || !inside(l.at, &room.pts) {
        return false;
    }
    let off = |c: &Outline| {
        let m = pole(&c.pts, 10.0 / r.mm);
        (m[0] - l.at[0]).hypot(m[1] - l.at[1])
    };
    let mut others = r.rooms.iter().filter(|c| c.h != room.h && c.storey == l.storey && c.pts.len() >= 3 && inside(l.at, &c.pts)).peekable();
    others.peek().is_none() || others.all(|c| off(room) <= off(c))
}

/// The objects that belong to a room: the labels in it, the doors and windows on its sides, the stairs in it and, on the
/// first storey, the mark of the entrance in it or on its side.
pub(crate) fn parts(r: &Read, room: &Outline) -> Vec<String> {
    let reach = OPENING_REACH_MM / r.mm;
    let labels = r.labels.iter().filter(|l| has_label(r, room, l)).map(|l| &l.h);
    let openings = r.openings.iter().filter(|o| has_opening(room, o, reach)).map(|o| &o.h);
    let stairs = r.stairs.iter().filter(|s| s.storey == room.storey && s.pts.len() >= 3 && inside(pole(&s.pts, 10.0 / r.mm), &room.pts)).map(|s| &s.h);
    let entries = r.entries.iter().filter(|e| room.storey == 1 && (inside(e.1, &room.pts) || on_side(e.1, None, room, reach))).map(|e| &e.0);
    labels.chain(openings).chain(stairs).chain(entries).cloned().collect()
}

fn room_of<'a>(r: &'a Read, key: &str) -> Result<&'a Outline, ApiErr> {
    r.rooms
        .iter()
        .find(|c| c.h == key && c.pts.len() >= 3)
        .ok_or_else(|| bad(format!("{key} is not a room of a house sketch (an outline on the layer {ROOM})")))
}

fn is_label(e: &EntityType) -> bool {
    matches!(split_layer(&e.common().layer), Some((LABEL, _)))
}

fn place_of(e: &EntityType) -> Option<P> {
    match e {
        EntityType::Text(t) => Some([t.insertion_point.x, t.insertion_point.y]),
        EntityType::MText(t) => Some([t.insertion_point.x, t.insertion_point.y]),
        _ => None,
    }
}

/// An edit of the room `key` with its parts. A name stays readable: it goes where the room goes and is neither turned nor
/// mirrored.
pub(crate) fn with_parts(doc: &mut CadDocument, key: &str, action: &str, p: &Value) -> Result<Touched, ApiErr> {
    if !matches!(action, "move" | "rotate" | "mirror" | "clone" | "delete") {
        return Err(bad(format!("\"with_parts\" goes with move, rotate, mirror, clone and delete, not {action}")));
    }
    let r = read_doc(doc);
    let room = room_of(&r, key)?;
    let mut own = parts(&r, room);
    if action == "delete" {
        // a door to a neighbour is the neighbour's too
        let reach = OPENING_REACH_MM / r.mm;
        own.retain(|h| !r.openings.iter().filter(|o| &o.h == h).any(|o| r.rooms.iter().any(|c| c.h != room.h && has_opening(c, o, reach))));
    }
    let mut p = p.clone();
    p["with_parts"] = Value::Null;
    if action == "rotate" && p.get("about").is_none_or(Value::is_null) {
        // all of them about the middle of the room, not each about its own
        let bb = doc.get_entity(handle(key)).ok_or_else(|| err("not_found", format!("no entity with handle {key}")))?.as_entity().bounding_box();
        p["about"] = json!([(bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0]);
    }
    let mut all = cad_edit(doc, &json!({"action": action, "target": key, "params": p}))?;
    for h in &own {
        let from = doc.get_entity(handle(h)).filter(|e| is_label(e)).and_then(place_of);
        let t = match (action, from) {
            ("rotate" | "mirror", Some(at)) => {
                let to = if action == "rotate" { turned(at, &p)? } else { mirrored(at, &p)? };
                let keep = p.get("keep").and_then(Value::as_bool).unwrap_or(false);
                let d = json!({"dx": to[0] - at[0], "dy": to[1] - at[1]});
                match (keep, to == at) {
                    (true, _) => cad_edit(doc, &json!({"action": "clone", "target": h, "params": d}))?,
                    (false, true) => continue,
                    (false, false) => cad_edit(doc, &json!({"action": "move", "target": h, "params": d}))?,
                }
            }
            _ => cad_edit(doc, &json!({"action": action, "target": h, "params": p}))?,
        };
        all.changed.extend(t.changed);
        all.created.extend(t.created);
        all.deleted.extend(t.deleted);
    }
    all.info.insert("parts".into(), json!(own));
    Ok(all)
}

fn pair(p: &Value, key: &str) -> Result<P, ApiErr> {
    sketch::need_point(p, key)
}

fn turned(at: P, p: &Value) -> Result<P, ApiErr> {
    let c = pair(p, "about")?;
    let (s, k) = p.get("deg").and_then(Value::as_f64).unwrap_or(0.0).to_radians().sin_cos();
    let (x, y) = (at[0] - c[0], at[1] - c[1]);
    Ok([c[0] + x * k - y * s, c[1] + x * s + y * k])
}

fn mirrored(at: P, p: &Value) -> Result<P, ApiErr> {
    let (a, b) = (pair(p, "p1")?, pair(p, "p2")?);
    let d = [b[0] - a[0], b[1] - a[1]];
    let t = ((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]);
    Ok([2.0 * (a[0] + d[0] * t) - at[0], 2.0 * (a[1] + d[1] * t) - at[1]])
}

/// Writes the kind of a room into its label (`SKT`, `kind:<kind>`); what else the record says stays.
fn set_kind(e: &mut EntityType, kind: &str) {
    let data = &mut e.common_mut().extended_data;
    let mut rec = ExtendedDataRecord::new("SKT");
    let old = data.get_record("SKT").map(|r| r.values.clone()).unwrap_or_default();
    let is_kind = |v: &XDataValue| matches!(v, XDataValue::String(s) if s.starts_with("kind:"));
    old.into_iter().filter(|v| !is_kind(v)).for_each(|v| rec.add_value(v));
    rec.add_value(XDataValue::String(format!("kind:{kind}")));
    data.upsert_record(rec);
}

/// The words of a label were changed by hand (`set_text`): when they name another kind of room, the kind that the label
/// carries for Sikkatu changes with them. A name that says no kind ("Masha's room") leaves it.
pub(crate) fn renamed(doc: &mut CadDocument, h: Handle) {
    let Some(e) = doc.get_entity_mut(h).filter(|e| is_label(e)) else { return };
    let Some(was) = sketch::kind_of_xdata(e) else { return };
    let words = match e {
        EntityType::Text(t) => &t.value,
        EntityType::MText(t) => &t.value,
        _ => return,
    };
    if let Some(now) = sketch::kind_of_name(&sketch::caption_name(&sketch::label_plain(words))).filter(|k| *k != was) {
        set_kind(e, now);
    }
}

/// `sketch_name {name, kind?}` on a room: its name and its kind, in the label it has or in a new one in its middle.
/// Without a kind the name says it, and a name that says none is `other`.
pub(crate) fn op_name(doc: &mut CadDocument, key: &str, p: &Value) -> Result<Touched, ApiErr> {
    let name = p.get("name").and_then(Value::as_str).map(sketch::sanitize).filter(|s| !s.is_empty()).ok_or_else(|| bad("params need \"name\""))?;
    let kind = match p.get("kind").and_then(Value::as_str) {
        Some(k) if KINDS.contains(&k) => k,
        Some(_) => return Err(bad(format!("\"kind\" is one of {}", KINDS.join(", ")))),
        None => sketch::kind_of_name(&name).unwrap_or("other"),
    };
    let r = read_doc(doc);
    let room = room_of(&r, key)?;
    let mut t = Touched::default();
    // the first one inside is the name that Sikkatu takes
    match r.labels.iter().find(|l| l.storey == room.storey && inside(l.at, &room.pts)) {
        Some(l) => {
            sketch::ensure_app(doc)?;
            let e = doc.get_entity_mut(handle(&l.h)).ok_or_else(|| err("internal", "the label is gone"))?;
            match e {
                EntityType::Text(x) => x.value = name.clone(),
                EntityType::MText(x) => x.value = sketch::mtext_escape(&name),
                _ => {}
            }
            set_kind(e, kind);
            t.changed.push(l.h.clone());
            t.info.insert("label".into(), json!(l.h));
        }
        None => {
            let h = sketch::add_label(doc, &room.pts, room.storey, kind, &name)?;
            t.info.insert("label".into(), json!(h));
            t.created.push(h);
        }
    }
    t.info.insert("name".into(), json!(name));
    t.info.insert("kind".into(), json!(kind));
    Ok(t)
}

fn storey(p: &Value, key: &str) -> Result<u8, ApiErr> {
    p.get(key)
        .and_then(Value::as_u64)
        .filter(|n| (1..=u64::from(MAX_STOREY)).contains(n))
        .map(|n| n as u8)
        .ok_or_else(|| bad(format!("params need \"{key}\", a storey 1..{MAX_STOREY}")))
}

/// Whether a door leads out of the house: one of its sides has no room of its storey behind it.
fn leads_out(r: &Read, o: &Opening) -> bool {
    let d = [o.b[0] - o.a[0], o.b[1] - o.a[1]];
    let l = d[0].hypot(d[1]);
    if l <= 0.0 {
        return false;
    }
    let (m, step) = (middle(o), BEHIND_MM / r.mm / l);
    [1.0, -1.0].iter().any(|s| {
        let q = [m[0] - d[1] * step * s, m[1] + d[0] * step * s];
        !r.rooms.iter().any(|c| c.storey == o.storey && inside(q, &c.pts))
    })
}

/// `sketch_copy_storey {from, to, openings?, replace?}`: the rooms of a storey with their names, and its doors and windows
/// unless `openings` is false, on another one. A door that leads out of the house stays behind (`doors_left`), and so
/// does the stair: it goes up from its own storey. A storey that has rooms is written over only with `replace`.
pub(crate) fn op_copy_storey(doc: &mut CadDocument, p: &Value) -> Result<Touched, ApiErr> {
    let (from, to) = (storey(p, "from")?, storey(p, "to")?);
    if from == to {
        return Err(bad("\"from\" and \"to\" are two storeys"));
    }
    let openings = p.get("openings").and_then(Value::as_bool).unwrap_or(true);
    let r = read_doc(doc);
    if !r.rooms.iter().any(|c| c.storey == from) {
        return Err(err("not_found", format!("storey {from} has no rooms to copy")));
    }
    let there = r.rooms.iter().filter(|c| c.storey == to).count();
    if there > 0 && p.get("replace").and_then(Value::as_bool) != Some(true) {
        return Err(err("already_exists", format!("storey {to} has {there} rooms already: \"replace\": true writes over them")));
    }
    let mut t = Touched::default();
    let of = |doc: &CadDocument, n: u8| -> Vec<(Handle, &'static str)> {
        doc.entities()
            .filter_map(|e| split_layer(&e.common().layer).filter(|(b, s)| *s == n && [ROOM, LABEL, DOOR, WINDOW].contains(b)).map(|(b, _)| (e.common().handle, b)))
            .collect()
    };
    for (h, _) in of(doc, to) {
        if doc.remove_entity(h).is_some() {
            t.deleted.push(format!("{:X}", h.value()));
        }
    }
    let out: Vec<Handle> = r.openings.iter().filter(|o| o.door && o.storey == from && leads_out(&r, o)).map(|o| handle(&o.h)).collect();
    let mut n: Map<String, Value> = Map::new();
    let mut left = 0;
    for (h, base) in of(doc, from) {
        if base == DOOR || base == WINDOW {
            if !openings {
                continue;
            }
            if out.contains(&h) {
                left += 1;
                continue;
            }
        }
        let made = crate::draw_ops::clone_entity(doc, h, &json!({}))?;
        let name = layer(base, to);
        sketch::ensure_layer(doc, &name, sketch::aci_of(base))?;
        for m in &made {
            if let Some(e) = doc.get_entity_mut(handle(m)) {
                e.as_entity_mut().set_layer(name.clone());
            }
        }
        t.created.extend(made);
        let what = match base {
            ROOM => "rooms",
            LABEL => "labels",
            DOOR => "doors",
            _ => "windows",
        };
        n.insert(what.into(), json!(n.get(what).and_then(Value::as_u64).unwrap_or(0) + 1));
    }
    n.insert("doors_left".into(), json!(left));
    n.insert("from".into(), json!(from));
    n.insert("to".into(), json!(to));
    t.info = n;
    Ok(t)
}
