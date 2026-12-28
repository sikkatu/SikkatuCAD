// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Sheets that another program has made ready, taken into a set: nothing on them is drawn again. They get their numbers in the
//! title block, and what that leaves empty is written in when it is known; what somebody has written there stays.
//!
//! A sheet is known by its frame, that of a paper of the standard at some scale, with the title block of form 3 in its lower
//! right corner. The words in a graph are found by where they lie, whatever program has put them there. A sheet that has
//! nothing in that corner gets the title block; one of another form stays as it is, and the screen says so.

use acadrust::entities::EntityType;
use acadrust::types::Handle;
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::check::{Block, Stand};
use super::form::{self, Graphs};
use super::pen::{Sheet, FRAME, TITLE};
use super::place::{Box4, P2};
use crate::refusal::Refusal;
use crate::view::ApiErr;

pub(crate) struct Ready {
    /// What the file is called.
    pub file: String,
    pub doc: CadDocument,
    pub stand: Stand,
    pub block: Block,
    /// What the title block calls it, or the name of the file.
    pub name: String,
}

/// Words of a drawing: the entity, which of its attributes, what they say and where their middle is.
struct Word {
    of: Handle,
    attribute: Option<usize>,
    says: String,
    at: P2,
}

fn words(doc: &CadDocument) -> Vec<Word> {
    // where the words lie on the screen, however they are set
    let scene = crate::scene_emit::build_scene_of(doc, doc.entities_in_block("*Model_Space"), crate::scene_emit::MAX_PRIMS);
    let mut out = Vec::new();
    for w in super::check::words(&scene.prims) {
        let Some(of) = u64::from_str_radix(w.h, 16).ok().map(Handle::from) else { continue };
        let says = w.text.trim().to_string();
        let attribute = match doc.get_entity(of) {
            Some(EntityType::Insert(i)) => match i.attributes.iter().position(|a| a.value.trim() == says) {
                Some(n) => Some(n),
                // words of the block itself: nobody can write others there
                None => continue,
            },
            Some(EntityType::Text(_) | EntityType::MText(_)) => None,
            _ => continue,
        };
        out.push(Word { of, attribute, says, at: w.middle() });
    }
    out
}

fn within(b: &Box4, p: P2) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

impl Ready {
    /// `file`: what the drawing is called. Refused when it has no frame.
    pub fn read(file: &str, doc: CadDocument) -> Result<Ready, ApiErr> {
        let about = super::memory::recall(&doc).map(|m| m.about);
        let Some(stand) = Stand::of(&doc, about.as_ref()) else {
            return Err(Refusal::bad("sheet_no_frame", format!("{file} has no frame of a paper of the standard: it is not a ready sheet")).param("ready").details(json!({"file": file})).into());
        };
        // one that was numbered before is known by its first name
        let first = about.as_ref().filter(|a| a["kind"] == "ready").and_then(|a| a["from"].as_str());
        let block = Block::of(&crate::scene_emit::build_scene_of(&doc, doc.entities_in_block("*Model_Space"), crate::scene_emit::MAX_PRIMS).prims, &stand);
        let mut out = Ready { file: first.unwrap_or(file).into(), name: String::new(), doc, stand, block };
        let said = match block {
            Block::Three => out.says("4").into_iter().map(|w| w.says).collect::<Vec<_>>().join(" "),
            Block::Other => out.title().unwrap_or_default(),
            Block::Empty => String::new(),
        };
        out.name = if said.is_empty() { out.file.rsplit_once('.').map_or(out.file.as_str(), |x| x.0).to_string() } else { said };
        Ok(out)
    }

    /// What a title block of another form calls the sheet: the longest of its largest words, the
    /// name of its file aside (`R-03`). The block is the smallest box that
    /// is drawn in the lower right corner of the frame.
    fn title(&self) -> Option<String> {
        let (f, c, k) = (self.stand.paper.frame(), self.stand.corner, self.stand.k);
        let at = [c[0] + f[2] * k, c[1] + f[1] * k];
        let boxes = self.doc.entities_in_block("*Model_Space").filter_map(|e| match e {
            EntityType::LwPolyline(l) if l.is_closed && l.vertices.len() == 4 => {
                let b = e.as_entity().bounding_box();
                let here = (b.max.x - at[0]).abs() < 0.5 * k && (b.min.y - at[1]).abs() < 0.5 * k;
                (here && b.max.x - b.min.x < 250.0 * k && b.max.y - b.min.y < 100.0 * k).then_some([b.min.x, b.min.y, b.max.x, b.max.y])
            }
            _ => None,
        });
        let b = boxes.min_by(|a, b| ((a[2] - a[0]) * (a[3] - a[1])).total_cmp(&((b[2] - b[0]) * (b[3] - b[1]))))?;
        let scene = crate::scene_emit::build_scene_of(&self.doc, self.doc.entities_in_block("*Model_Space"), crate::scene_emit::MAX_PRIMS);
        let said: Vec<(f64, String)> = super::check::words(&scene.prims).iter().filter(|w| within(&b, w.middle())).map(|w| (w.cap, w.text.trim().to_string())).filter(|w| super::set::letter_of(&w.1).is_none_or(|l| super::set::called_by(l) != w.1)).collect();
        let tall = said.iter().map(|w| w.0).fold(0.0, f64::max);
        said.into_iter().filter(|w| w.0 > 0.95 * tall).map(|w| w.1).max_by_key(|t| t.chars().count())
    }

    /// The box of a graph in the drawing.
    fn cell(&self, graph: &str) -> Option<Box4> {
        let b = form::cell("3", graph, &self.stand.paper)?;
        let (c, k) = (self.stand.corner, self.stand.k);
        Some([c[0] + b[0] * k, c[1] + b[1] * k, c[0] + b[2] * k, c[1] + b[3] * k])
    }

    /// The words in a graph in the order they are read.
    fn says(&self, graph: &str) -> Vec<Word> {
        let Some(b) = self.cell(graph) else { return Vec::new() };
        let mut out: Vec<Word> = words(&self.doc).into_iter().filter(|w| within(&b, w.at)).collect();
        out.sort_by(|p, q| q.at[1].total_cmp(&p.at[1]).then(p.at[0].total_cmp(&q.at[0])));
        out
    }

    /// A word that has `sheet:R-07` in its XDATA `SKT` sends the reader to that sheet: it says the number that the sheet has in
    /// this set, or the name again when the sheet is not here.
    pub fn sent(mut self, to: &dyn Fn(&str) -> Option<String>) -> Ready {
        let refers = |e: &EntityType| -> Option<String> {
            let values = &e.common().extended_data.get_record("SKT")?.values;
            values.iter().find_map(|v| if let acadrust::xdata::XDataValue::String(s) = v { s.strip_prefix("sheet:") } else { None }).and_then(super::set::letter_of).map(super::set::called_by)
        };
        let found: Vec<(Handle, String)> = self.doc.entities().filter_map(|e| Some((e.common().handle, refers(e)?))).collect();
        for (h, name) in found {
            let says = to(&name).unwrap_or(name);
            match self.doc.get_entity_mut(h) {
                Some(EntityType::Text(t)) => t.value = says,
                Some(EntityType::MText(t)) => t.value = says,
                _ => {}
            }
        }
        self
    }

    /// The sheet with these words in its title block: `number` and `count` in place of those that are there, the others only
    /// where the graph is empty: what the model calls itself (`model`) too. Tells which graphs have other words than were given.
    pub fn numbered(self, g: &Graphs, model: &Graphs, number: Option<String>, count: Option<String>, lang: &str) -> Result<(CadDocument, Vec<String>), String> {
        match self.block {
            Block::Three => {}
            // its words would lie on those of somebody else
            Block::Other => return Ok((self.doc, Vec::new())),
            Block::Empty => {
                let mut g = g.clone();
                model.iter().for_each(|(k, x)| _ = g.entry(k.clone()).or_insert_with(|| x.clone()));
                g.insert("4".into(), self.name.clone());
                g.extend([("7", number), ("8", count)].into_iter().filter_map(|(k, n)| Some((k.to_string(), n?))));
                let mut s = Sheet::over(self.doc, self.stand.k);
                for (name, width) in [(TITLE, 18), (FRAME, 50)] {
                    if !s.doc.layers.contains(name) {
                        s.layer(name, 7, width);
                    }
                }
                form::block(&mut s, &self.stand.paper, self.stand.corner, "3", &g, lang);
                return Ok((s.doc, Vec::new()));
            }
        }
        let mut fill = Graphs::new();
        let mut other = Vec::new();
        let mut gone: Vec<Handle> = Vec::new();
        let mut set: Vec<(Handle, usize, String)> = Vec::new();
        for (graph, new) in [("7", number), ("8", count)] {
            let there = self.says(graph);
            let new = new.unwrap_or_default();
            if let Some(w) = there.iter().find(|w| w.attribute.is_some()) {
                set.push((w.of, w.attribute.unwrap_or(0), new));
                continue;
            }
            gone.extend(there.iter().map(|w| w.of));
            if !new.is_empty() {
                fill.insert(graph.into(), new);
            }
        }
        for graph in ["1", "2", "3", "6", "9"] {
            let Some(new) = g.get(graph).or(model.get(graph)) else { continue };
            let there = self.says(graph).into_iter().map(|w| w.says).collect::<Vec<_>>().join(" ");
            if there.is_empty() {
                fill.insert(graph.into(), new.clone());
            } else if there != *new && g.contains_key(graph) {
                other.push(graph.to_string());
            }
        }
        // the people of a row that has nobody
        for (graph, new) in g.iter().filter(|(k, _)| k.starts_with("11.") || k.starts_with("10.")) {
            let row = graph.split_once('.').map_or("", |x| x.1);
            if self.says(&format!("11.{row}")).is_empty() && (graph.starts_with("11.") || self.says(graph).is_empty()) {
                fill.insert(graph.clone(), new.clone());
            }
        }
        let Ready { mut doc, stand, .. } = self;
        for h in gone {
            doc.remove_entity(h);
        }
        let here: std::collections::HashSet<Handle> = doc.entities().map(|e| e.common().handle).collect();
        for b in doc.block_records.iter_mut() {
            b.entity_handles.retain(|h| here.contains(h));
        }
        for (h, n, says) in set {
            if let Some(EntityType::Insert(i)) = doc.get_entity_mut(h) {
                if let Some(a) = i.attributes.get_mut(n) {
                    a.value = says;
                }
            }
        }
        let mut s = Sheet::over(doc, stand.k);
        if !s.doc.layers.contains(TITLE) {
            s.layer(TITLE, 7, 18);
        }
        form::fill(&mut s, &stand.paper, stand.corner, "3", &fill, lang);
        Ok((s.doc, other))
    }

    /// What is remembered of it: enough to number it again.
    pub fn about(&self, no: usize, total: usize) -> J {
        let c = self.stand.corner;
        json!({
            "v": 1, "key": format!("ready:{}", self.file), "kind": "ready", "name": self.name, "no": no, "total": total, "paper": self.stand.paper.name, "scale": self.stand.k,
            "paper_at": c, "form": if self.block == Block::Other { "other" } else { "3" }, "from": self.file, "lie": {"corner": [c[0] + self.stand.paper.size[0] * self.stand.k, c[1]], "shift": [0.0, 0.0], "view": [0.0, 0.0, -1.0, -1.0]}, "shows": {},
        })
    }
}
