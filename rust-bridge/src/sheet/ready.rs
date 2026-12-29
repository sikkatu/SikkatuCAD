// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Sheets that another program has made ready, taken into a set: nothing on them is drawn again. They get their numbers in the
//! title block, and what that leaves empty is written in when it is known; what somebody has written there stays.
//!
//! A sheet is known by its frame, that of a paper of the standard at some scale, with the title block of form 3 in its lower
//! right corner. The words in a graph are found by where they lie, whatever program has put them there. A sheet that has
//! nothing in that corner gets the title block; one of another form stays as it is, and the screen says so.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use acadrust::entities::EntityType;
use acadrust::types::Handle;
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::check::{Block, Stand};
use super::form::{self, Graphs};
use super::links::{elements, told, Page};
use super::pen::{Sheet, FRAME, TITLE};
use super::place::{add, dot, grow, inside, len, mul, sub, Shape, Box4, NOTHING, P2};
use crate::plan_sheet::{Of, Plan};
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
    /// What the file is known by: a hash of its bytes.
    pub sha: Option<String>,
    /// The elements that were changed after it was drawn.
    pub outdated: Vec<Outdated>,
}

/// An element that a ready sheet shows otherwise than the model has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Outdated {
    pub guid: String,
    /// `moved`: elsewhere or of another size, `gone`: not in the model any more, `new`: not on the plan.
    pub how: &'static str,
}

impl Outdated {
    /// Of a sheet most of whose elements are not in this model: it is of another house.
    pub const STRANGE: &str = "strange";
}

/// How far the line of an element may lie from its place in the model and be drawn right, millimetres: plaster and the way a
/// program draws a corner.
const SLACK: f64 = 30.0;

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

/// What a word that belongs to an element says: its mark. For an element that the model has no more.
pub(crate) fn mark_on(doc: &CadDocument, guid: &str) -> Option<String> {
    doc.entities().find_map(|e| match e {
        EntityType::Text(t) if told(e, "guid:") == Some(guid) => Some(t.value.trim().to_string()),
        _ => None,
    })
}

/// The names of sheets in a text, `A-30`, each a word of its own, and where they stand.
fn names_in(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    for (i, _) in text.char_indices().filter(|x| x.1.is_ascii_uppercase()) {
        let name = text.get(i..i + 4).filter(|n| n.as_bytes()[1] == b'-' && n[2..].bytes().all(|b| b.is_ascii_digit()));
        let alone = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '-');
        // a full stop ends the sentence, or goes on with a number
        let end = text.get(i + 4..).map(|t| (t.chars().next(), t.chars().nth(1)));
        let ends = end.is_some_and(|(a, b)| alone(a) && !(matches!(a, Some('.' | ',')) && b.is_some_and(|b| b.is_ascii_digit())));
        if let (Some(n), true, true) = (name, alone(text[..i].chars().next_back()), ends) {
            out.push((i..i + 4, n.to_string()));
        }
    }
    out
}

/// Whether a text is this sentence with other names of sheets in it.
fn made_of(text: &str, sentence: &str) -> bool {
    let mut left = text;
    let mut from = 0;
    for (r, _) in names_in(sentence) {
        let Some(rest) = left.strip_prefix(&sentence[from..r.start]) else { return false };
        // the number that stands there, `9`, `КД-2` or the name itself
        left = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '-');
        from = r.end;
    }
    left == &sentence[from..]
}

/// A shorter word in place of a longer one stands as near to the name that it goes with as that one: at its right end when the
/// name is on the right.
fn beside(t: &mut acadrust::entities::Text, says: &str, own: Handle, short: &[(Handle, P2)]) {
    use acadrust::entities::TextHorizontalAlignment as H;
    if t.horizontal_alignment != H::Left || t.alignment_point.is_some() {
        return;
    }
    let wide = |s: &str| crate::font::text_width(s, t.height) * t.width_factor;
    let (was, now) = (wide(&t.value), wide(says));
    let (s, c) = crate::exact::sin_cos(t.rotation);
    let near = short.iter().filter(|(h, _)| *h != own).filter_map(|(_, p)| {
        let d = [p[0] - t.insertion_point.x, p[1] - t.insertion_point.y];
        let (along, across) = (d[0] * c + d[1] * s, d[1] * c - d[0] * s);
        let far = (along - was / 2.0).abs().max(across.abs());
        (far < 6.0 * t.height).then_some((far, along))
    });
    if near.min_by(|a, b| a.0.total_cmp(&b.0)).is_some_and(|(_, along)| along > was) {
        t.insertion_point.x += (was - now) * c;
        t.insertion_point.y += (was - now) * s;
    }
}

/// How far a point is from a line between two others.
fn off(p: P2, a: P2, b: P2) -> f64 {
    let (d, v) = (sub(b, a), sub(p, a));
    let t = (dot(d, v) / dot(d, d).max(1e-9)).clamp(0.0, 1.0);
    len(sub(v, mul(d, t)))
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
        let sha = about.as_ref().and_then(|a| a["sha"].as_str()).map(str::to_string);
        let mut out = Ready { file: first.unwrap_or(file).into(), name: String::new(), doc, stand, block, sha, outdated: Vec::new() };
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
    /// this set, or the name again when the sheet is not here. In a sentence only the name is another one: "on sheet A-30" is
    /// "on sheet 9". The sentence as it was stays in the same record (`said:`), for the next numbers.
    pub fn sent(mut self, to: &dyn Fn(&str) -> Option<String>) -> Ready {
        let found: Vec<(Handle, Option<String>, String)> = self.doc.entities().filter_map(|e| {
            let says = match e {
                EntityType::Text(t) => &t.value,
                EntityType::MText(t) => &t.value,
                _ => return None,
            };
            let name = told(e, "sheet:").and_then(super::set::letter_of).map(super::set::called_by);
            // what a person has written in its place since then stays
            let says = told(e, "said:").filter(|was| made_of(says, was)).unwrap_or(says).to_string();
            let known = names_in(&says);
            if name.is_none() && (told(e, "guid:").is_some() || !known.iter().any(|(_, n)| to(n).is_some())) {
                return None;
            }
            Some((e.common().handle, name, says))
        }).collect();
        if !found.is_empty() {
            let _ = crate::sketch::ensure_app(&mut self.doc);
        }
        let short: Vec<(Handle, P2)> = words(&self.doc).into_iter().filter(|w| w.says.chars().count() <= 3).map(|w| (w.of, w.at)).collect();
        for (h, name, was) in found {
            let known = names_in(&was);
            // the name alone, or the name in other words
            let sentence = known.iter().any(|(r, _)| r.len() < was.trim().len());
            let says = if sentence {
                let mut out = was.clone();
                for (r, n) in known.iter().rev() {
                    if let Some(t) = to(n) { out.replace_range(r.clone(), &t); }
                }
                out
            } else {
                let Some(n) = &name else { continue };
                to(n).unwrap_or_else(|| n.clone())
            };
            let Some(e) = self.doc.get_entity_mut(h) else { continue };
            match e {
                EntityType::Text(t) => {
                    beside(t, &says, h, &short);
                    t.value.clone_from(&says);
                }
                EntityType::MText(t) => t.value.clone_from(&says),
                _ => {}
            }
            if sentence {
                use acadrust::xdata::{ExtendedDataRecord, XDataValue};
                let kept: Vec<String> = e.common().extended_data.get_record("SKT").into_iter().flat_map(|r| &r.values)
                    .filter_map(|v| if let XDataValue::String(s) = v { Some(s.clone()) } else { None }).filter(|s| !s.starts_with("sheet:") && !s.starts_with("said:")).collect();
                let mut rec = ExtendedDataRecord::new("SKT");
                let first = known.iter().find(|(_, n)| to(n).is_some()).or(known.first()).map(|x| x.1.clone());
                first.or(name).into_iter().for_each(|n| rec.add_value(XDataValue::String(format!("sheet:{n}"))));
                rec.add_value(XDataValue::String(format!("said:{was}")));
                kept.into_iter().for_each(|s| rec.add_value(XDataValue::String(s)));
                e.common_mut().extended_data.upsert_record(rec);
            }
        }
        self
    }

    /// Whether this sheet is a plan of the storey: it shows nearly all of its walls, openings and rooms by their GlobalIds. A side
    /// of the house shows the outer walls, a section some of all; a plan of the concrete is of another section.
    pub fn is_plan_of(&self, plan: &Plan) -> bool {
        if super::set::letter_of(&self.file).is_some_and(|l| l.0 != 'A') {
            return false;
        }
        let here: HashSet<&str> = self.doc.entities().flat_map(elements).collect();
        let most = |of: &mut dyn Iterator<Item = &Of>| {
            let all: HashSet<&str> = of.filter_map(|g| g.as_deref()).collect();
            all.is_empty() || all.iter().filter(|g| here.contains(**g)).count() * 5 >= all.len() * 4
        };
        !here.is_empty()
            && plan.bodies.iter().any(|b| b.1.is_some())
            && most(&mut plan.bodies.iter().map(|b| &b.1))
            && most(&mut plan.openings.iter().filter(|o| o.filled).map(|o| &o.guid))
            && most(&mut plan.rooms.iter().map(|r| &r.guid))
    }

    /// What the model has otherwise than this plan of a storey: walls, columns and windows that stand elsewhere or are of another
    /// size, what is new. The sheet may lie elsewhere than the model: most of the elements say how far.
    pub fn differs(&self, plan: &Plan) -> Vec<Outdated> {
        let (here, shared) = Page::bodies(&self.doc);
        let any: HashSet<&str> = self.doc.entities().flat_map(elements).collect();
        let boxed = |points: &mut dyn Iterator<Item = P2>| { let mut b = NOTHING; points.for_each(|p| grow(&mut b, p)); b };
        let mut own: Vec<(&str, Box4)> = plan.bodies.iter().filter_map(|(s, g)| Some((g.as_deref()?, boxed(&mut s.iter().flatten().copied())))).collect();
        // a door is drawn with the way it swings, and no two programs do that alike
        own.extend(plan.openings.iter().filter(|o| o.filled && !o.door).filter_map(|o| {
            let h = mul(o.across, o.thick / 2.0);
            Some((o.guid.as_deref()?, boxed(&mut [add(o.a, h), add(o.b, h), sub(o.a, h), sub(o.b, h)].into_iter())))
        }));
        // several bodies of one element
        let mut of: BTreeMap<&str, Box4> = BTreeMap::new();
        for (g, b) in own {
            let to = of.entry(g).or_insert(NOTHING);
            grow(to, [b[0], b[1]]);
            grow(to, [b[2], b[3]]);
        }
        let pairs: Vec<(&str, Box4, Box4)> = of.iter().filter_map(|(g, b)| Some((*g, *b, *here.get(g)?))).collect();
        let middle = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.0) };
        let shift = [0, 1].map(|i| middle(pairs.iter().flat_map(|(_, m, s)| [s[i] - m[i], s[i + 2] - m[i + 2]]).collect()));
        let far = |m: &Box4, s: &Box4| (0..4).map(|i| (s[i] - m[i] - shift[i % 2]).abs()).fold(0.0, f64::max);
        let mut out: Vec<Outdated> = pairs.iter().filter(|(_, m, s)| far(m, s) > SLACK).map(|(g, ..)| Outdated { guid: g.to_string(), how: "moved" }).collect();
        // walls that are drawn as one: a corner of the model that lies in no wall of the sheet has moved
        let walls: Shape = shared.iter().map(|x| x.1.clone()).collect();
        let near = |p: P2| walls.iter().any(|l| (0..l.len()).any(|i| off(p, l[i], l[(i + 1) % l.len()]) <= SLACK));
        let joined: BTreeSet<&str> = shared.iter().flat_map(|x| x.0.iter().copied()).collect();
        let strays = |g: &str| plan.bodies.iter().filter(|b| b.1.as_deref() == Some(g)).flat_map(|b| b.0.iter().flatten()).map(|p| add(*p, shift)).any(|p| !near(p) && !inside(p, &walls));
        let strayed: Vec<Outdated> = joined.iter().filter(|g| strays(g)).map(|g| Outdated { guid: g.to_string(), how: "moved" }).collect();
        let held = pairs.len() + joined.len();
        out.extend(strayed);
        // a sheet that is turned, or drawn in another way, cannot be held against the model like this
        if out.len() * 2 > held {
            out.clear();
        }
        let shown = plan.bodies.iter().map(|b| &b.1).chain(plan.openings.iter().filter(|o| o.filled).map(|o| &o.guid)).chain(plan.rooms.iter().map(|r| &r.guid));
        let new: BTreeSet<&str> = shown.filter_map(|g| g.as_deref()).filter(|g| !any.contains(g)).collect();
        out.extend(new.into_iter().map(|g| Outdated { guid: g.into(), how: "new" }));
        out
    }

    /// The elements that this sheet shows and the model has no more, and of those that others have found (`changed`) the ones on it.
    pub fn outdated_by(&mut self, there: &dyn Fn(&str) -> bool, changed: &BTreeSet<String>) {
        let here: BTreeSet<String> = self.doc.entities().flat_map(elements).map(str::to_string).collect();
        let (all, mut gone) = (here.len(), 0);
        for g in here {
            if self.outdated.iter().any(|o| o.guid == g) {
                continue;
            }
            if !there(&g) {
                gone += 1;
                self.outdated.push(Outdated { guid: g, how: "gone" });
            } else if changed.contains(&g) {
                self.outdated.push(Outdated { guid: g, how: "moved" });
            }
        }
        if gone * 2 > all {
            self.outdated = vec![Outdated { guid: String::new(), how: Outdated::STRANGE }];
        }
    }

    /// The words that the title block has in these graphs.
    pub fn words_of(&self, graph: &str) -> Option<String> {
        if self.block != Block::Three {
            return None;
        }
        Some(self.says(graph).into_iter().map(|w| w.says).collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty())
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
            "paper_at": c, "form": if self.block == Block::Other { "other" } else { "3" }, "from": self.file, "sha": self.sha, "lie": {"corner": [c[0] + self.stand.paper.size[0] * self.stand.k, c[1]], "shift": [0.0, 0.0], "view": [0.0, 0.0, -1.0, -1.0]}, "shows": {},
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_sheets_are_words_of_their_own() {
        let names = |t: &str| names_in(t).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(names("на листе A-30."), ["A-30"]);
        assert_eq!(names("A-30, R-04 и (S-01)"), ["A-30", "R-04", "S-01"]);
        assert_eq!(names("BA-30, A-30-1, A-300, A-30.5, A-30b, а-30, A30, A-3"), Vec::<String>::new());
    }

    #[test]
    fn a_sentence_is_known_with_other_numbers_in_it() {
        let was = "Полы на листе A-30, оси на A-51.";
        assert!(made_of("Полы на листе 7, оси на КД-2.", was) && made_of(was, was));
        assert!(!made_of("Полы на листе 7, оси на 9, и стяжка.", was) && !made_of("Пол на листе 7, оси на 9.", was));
    }

    #[test]
    fn a_point_is_as_far_from_a_line_as_from_its_nearest_place() {
        assert_eq!(off([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]), 3.0);
        assert_eq!(off([13.0, 4.0], [0.0, 0.0], [10.0, 0.0]), 5.0);
        assert_eq!(off([3.0, 4.0], [0.0, 0.0], [0.0, 0.0]), 5.0);
    }
}
