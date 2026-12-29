// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `find` by words: the elements of a model as a person looks for them, by a name, a mark, a storey, a kind or the GlobalId.
use std::collections::HashMap;

use super::ifc_takeoff::{natural, whole_of, Reader, KINDS};
use super::*;

/// Letters as they are compared: small, and `ё` as people type it.
fn fold(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// One word of the request.
struct Word {
    small: String,
    /// A GlobalId tells large letters from small ones.
    exact: String,
    /// Kinds that the word names in the language of the one who asks.
    kinds: Vec<String>,
}

/// From this length on a word can be the beginning of a GlobalId.
const GUID_PART: usize = 6;

impl IfcDoc {
    /// `find {text?, storey?, kinds?, as_kinds?, limit?}`: the elements on the screen, storey by storey, kind by kind, by name.
    /// Bars of one name in one element are one row with their `count`.
    pub(super) fn find_by_words(&self, req: &Value) -> Result<Value, ApiErr> {
        let strings = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(str::to_string).collect() };
        let named: HashMap<String, Vec<String>> =
            req.get("as_kinds").and_then(|x| x.as_object()).into_iter().flatten().map(|(w, k)| (fold(w), strings(k))).collect();
        let text = req.get("text").and_then(|x| x.as_str()).unwrap_or("");
        let words: Vec<Word> = text
            .split_whitespace()
            .map(|w| {
                let small = fold(w);
                Word { kinds: named.get(&small).cloned().unwrap_or_default(), small, exact: w.to_string() }
            })
            .collect();
        let storey = req.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty());
        let kinds = strings(&req["kinds"]);
        if let Some(k) = kinds.iter().find(|k| !KINDS.contains(&k.split(':').next().unwrap_or(k))) {
            return Err(err("bad_args", format!("no such kind: {k:?}, there are {}", KINDS.join(", "))));
        }
        let limit = req.get("limit").and_then(|x| x.as_u64()).unwrap_or(1000).min(20_000) as usize;

        let order: HashMap<EntityId, usize> = self.storey_list().iter().enumerate().map(|(i, (_, id))| (*id, i)).collect();
        if let Some(s) = storey {
            let known = order.keys().any(|id| self.guid_of(*id).as_deref() == Some(s) || self.name_of(*id).as_deref() == Some(s));
            if !known && s != "-" {
                return Err(err("not_found", format!("no storey {s:?}")));
            }
        }
        let r = Reader::new(&self.model, self.schema, false)?;
        let mut rows: Vec<((usize, usize, String, u64), Value)> = Vec::new();
        // bars of one name in one element: where their row is
        let mut together: HashMap<(Option<EntityId>, Option<String>), usize> = HashMap::new();
        let mut total = 0;
        for info in &self.render_scene().infos {
            let id = EntityId(info.entity);
            let kind = r.shown_as(id);
            let whole_kind = if kind == "other" { format!("other:{}", info.class) } else { kind.to_string() };
            if !kinds.is_empty() && !kinds.iter().any(|k| *k == whole_kind || k == kind) {
                continue;
            }
            let level = r.storey(id);
            let (level_guid, level_name) = (level.and_then(|s| self.guid_of(s)), level.and_then(|s| self.name_of(s)));
            let there = match storey {
                None => true,
                Some("-") => level.is_none(),
                Some(s) => level_guid.as_deref() == Some(s) || level_name.as_deref() == Some(s),
            };
            if !there {
                continue;
            }
            let (Some(guid), name) = (self.guid_of(id), self.name_of(id)) else { continue };
            let host = whole_of(&self.model, self.schema, id);
            let told = |attr: &str| super::ifc_concrete::text(&self.model, self.schema, id, attr).filter(|t| !t.is_empty());
            let (tag, form) = (told("Tag"), r.type_of(id).and_then(|t| self.name_of(t)).or_else(|| told("ObjectType")));
            let host_name = host.and_then(|h| self.name_of(h));
            let fields: Vec<String> =
                [name.as_deref(), tag.as_deref(), form.as_deref(), level_name.as_deref(), host_name.as_deref(), Some(info.class.as_str())].into_iter().flatten().map(fold).collect();
            let meant = words.iter().all(|w| {
                w.kinds.iter().any(|k| k == kind || *k == whole_kind)
                    || fields.iter().any(|f| f.contains(&w.small))
                    || w.exact.len() >= GUID_PART && guid.starts_with(&w.exact)
            });
            if !meant {
                continue;
            }
            total += 1;
            if kind == "rebar" {
                if let Some(&at) = together.get(&(host, name.clone())) {
                    let row: &mut Value = &mut rows[at].1;
                    row["count"] = json!(row["count"].as_u64().unwrap_or(1) + 1);
                    continue;
                }
                together.insert((host, name.clone()), rows.len());
            }
            let mut row = json!({"guid": guid, "class": info.class, "name": name, "kind": whole_kind, "storey": level_name});
            for (key, value) in [("tag", tag), ("type", form), ("in", host_name)] {
                if let Some(x) = value {
                    row[key] = json!(x);
                }
            }
            if kind == "rebar" {
                row["count"] = json!(1);
            }
            let place = KINDS.iter().position(|k| *k == kind).unwrap_or(KINDS.len());
            let floor = level.and_then(|s| order.get(&s).copied()).unwrap_or(usize::MAX);
            rows.push(((floor, place, natural(&fold(name.as_deref().unwrap_or(""))), id.0), row));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let items: Vec<Value> = rows.iter().take(limit).map(|x| x.1.clone()).collect();
        Ok(json!({"total": total, "rows": rows.len(), "returned": items.len(), "items": items}))
    }
}
