// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What leads from one sheet to another and to the model. A word with `sheet:A-30` in its XDATA `SKT` is the name of a ready
//! sheet by its file, `no:7` the seventh of the same set, "sheet 7" in words the same; `guid:` is the element of the model
//! that a line or a word shows. From these come the links of a PDF, what a touch of a sheet leads to, and the sheets that
//! show an element.
//!
//! Boxes and points are millimetres of the paper from its lower left corner.

use std::collections::{BTreeMap, HashMap, HashSet};

use acadrust::entities::EntityType;
use acadrust::types::Handle;
use acadrust::xdata::XDataValue;
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::check::{sent_to, words, Stand};
use super::place::{grow, Box4, P2, NOTHING};
use super::set::{called_by, letter_of};
use crate::scene::Scene;

/// A mark of a cut has its name beside the number of the sheet, no farther than this, millimetres.
const BESIDE: f64 = 6.0;

/// The first text of a record `SKT` that begins with `key`, without it.
pub(crate) fn told<'a>(e: &'a EntityType, key: &str) -> Option<&'a str> {
    let values = &e.common().extended_data.get_record("SKT")?.values;
    values.iter().find_map(|v| if let XDataValue::String(s) = v { s.strip_prefix(key) } else { None })
}

/// The elements of the model that an entity shows, the one it is drawn for first.
pub(crate) fn elements(e: &EntityType) -> Vec<&str> {
    let values = e.common().extended_data.get_record("SKT").map(|r| r.values.as_slice()).unwrap_or_default();
    values.iter().filter_map(|v| if let XDataValue::String(s) = v { s.strip_prefix("guid:").or_else(|| s.strip_prefix("also:")) } else { None }).collect()
}

/// A sheet among the others: where its paper lies, and what it is called by.
pub(crate) struct Page<'a> {
    pub file: &'a str,
    doc: &'a CadDocument,
    stand: Option<Stand>,
    /// `A-30`: the letter and the number of the file that it was made from.
    called: Option<String>,
    /// The set it is in and its number there; one of another program has none before it is numbered.
    no: Option<(String, u64)>,
    said: Vec<Said>,
}

/// A word of a sheet and the entity that says it.
struct Said {
    text: String,
    h: String,
    cap: f64,
    area: Box4,
}

/// A place of a sheet that leads to another one, by its place in the list.
pub(crate) struct Link {
    pub area: Box4,
    pub says: String,
    pub to: usize,
    /// What it means there: the title of the cut or of the detail.
    pub there: Option<Box4>,
}

fn scene_of(doc: &CadDocument) -> Scene {
    crate::scene_emit::build_scene_of(doc, doc.entities_in_block("*Model_Space"), crate::scene_emit::MAX_PRIMS)
}

fn entity<'a>(doc: &'a CadDocument, h: &str) -> Option<&'a EntityType> {
    // a part of a block answers for the block
    u64::from_str_radix(h.split('/').next()?, 16).ok().and_then(|h| doc.get_entity(Handle::from(h)))
}

impl<'a> Page<'a> {
    pub fn of(file: &'a str, doc: &'a CadDocument) -> Page<'a> {
        let about = super::memory::recall(doc).map(|m| m.about);
        let from = about.as_ref().and_then(|a| a["from"].as_str()).unwrap_or(file);
        let no = about.as_ref().and_then(|a| Some((a["designation"].as_str().or(a["set"].as_str()).unwrap_or("").to_string(), a["no"].as_u64()?)));
        let mut out = Page { file, stand: Stand::of(doc, about.as_ref()), called: letter_of(from).map(called_by), no, doc, said: Vec::new() };
        let scene = scene_of(doc);
        out.said = words(&scene.prims).iter().filter_map(|w| Some(Said { text: w.text.trim().to_string(), h: w.h.into(), cap: w.cap, area: out.on_paper(&w.bounds())? })).collect();
        out
    }

    /// A box of the drawing in millimetres of the paper.
    fn on_paper(&self, b: &Box4) -> Option<Box4> {
        let s = self.stand.as_ref()?;
        Some([0, 1, 2, 3].map(|i| (b[i] - s.corner[i % 2]) / s.k))
    }

    fn size(&self) -> Option<P2> {
        self.stand.as_ref().map(|s| s.paper.size)
    }

    /// The names of the sheets that a word sends the reader to, `None` for one of this set by its number.
    fn sends(&self, w: &Said) -> Option<Result<String, u64>> {
        let e = entity(self.doc, &w.h);
        if let Some(name) = e.and_then(|e| told(e, "sheet:")).and_then(letter_of) {
            return Some(Ok(called_by(name)));
        }
        if let Some(n) = e.and_then(|e| told(e, "no:")).and_then(|n| n.parse().ok()) {
            return Some(Err(n));
        }
        self.no.as_ref()?;
        sent_to(&w.text).first().map(|n| Err(*n))
    }

    /// The places of this sheet that lead to others.
    pub fn links(&self, all: &[Page]) -> Vec<Link> {
        let mut out: Vec<Link> = Vec::new();
        for w in &self.said {
            let to = match self.sends(w) {
                Some(Ok(name)) => all.iter().position(|p| p.called.as_deref() == Some(name.as_str())),
                Some(Err(n)) => all.iter().position(|p| p.no.as_ref().zip(self.no.as_ref()).is_some_and(|(a, b)| a.0 == b.0 && a.1 == n)),
                None => None,
            };
            let Some(to) = to.filter(|to| !std::ptr::eq(all[*to].doc, self.doc)) else { continue };
            let (mut area, mut there) = (w.area, None);
            // the name of the cut beside the number of its sheet leads there too
            if w.text.chars().count() <= 6 {
                let near = self.said.iter().filter(|o| o.h != w.h && (1..=3).contains(&o.text.chars().count()) && o.cap >= w.cap && self.sends(o).is_none() && entity(self.doc, &o.h).is_some_and(|e| elements(e).is_empty()));
                let near = near.map(|o| (gap(&area, &o.area), o)).filter(|x| x.0 < BESIDE).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, o)) = near {
                    area = [area[0].min(o.area[0]), area[1].min(o.area[1]), area[2].max(o.area[2]), area[3].max(o.area[3])];
                    there = all[to].titled(&o.text);
                }
            }
            out.push(Link { area: [area[0] - 1.0, area[1] - 1.0, area[2] + 1.0, area[3] + 1.0], says: w.text.clone(), to, there });
        }
        out
    }

    /// Where the cut or the detail of this name is on the sheet: its title, `1–1` or `Section 1-1`, or the name alone in the
    /// largest letters.
    fn titled(&self, name: &str) -> Option<Box4> {
        let titles = ['–', '-', '—'].map(|c| format!("{name}{c}{name}"));
        let of = |s: &&Said| s.text.split_whitespace().any(|w| titles.iter().any(|t| t == w));
        let alone = || self.said.iter().filter(|s| s.text == name).max_by(|a, b| a.cap.total_cmp(&b.cap));
        self.said.iter().find(of).or_else(alone).map(|s| s.area)
    }

    /// Where an element of the model is drawn on this sheet: a box for each group of what lies together.
    pub fn shows(&self, guid: &str) -> Vec<Box4> {
        let mut out: Vec<Box4> = Vec::new();
        let boxes: Vec<Box4> = {
            let scene = scene_of(self.doc);
            let mut of: HashMap<&str, bool> = HashMap::new();
            let mine = scene.prims.iter().filter(|p| {
                let h = crate::scene_emit::prim_meta(p).h.as_str();
                *of.entry(h).or_insert_with(|| entity(self.doc, h).is_some_and(|e| elements(e).contains(&guid)))
            });
            mine.filter_map(|p| self.on_paper(&crate::draw_ops::prim_bbox(p))).collect()
        };
        for mut b in boxes {
            // what lies within some millimetres is one thing: a window with its sign and its mark
            while let Some(i) = out.iter().position(|o| gap(o, &b) < 3.0) {
                let o = out.swap_remove(i);
                b = [b[0].min(o[0]), b[1].min(o[1]), b[2].max(o[2]), b[3].max(o[3])];
            }
            out.push(b);
        }
        out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        out
    }

    /// What is at a place of the sheet, no farther than `reach` from it: the words there first, then the nearest line, then the
    /// smallest thing that the place lies in. The elements of the model that it shows, and its words.
    pub fn at(&self, at: P2, reach: f64) -> Option<(Vec<String>, String)> {
        let told = |h: &str| -> Option<Vec<String>> { entity(self.doc, h).map(|e| elements(e).into_iter().map(str::to_string).collect::<Vec<_>>()).filter(|l| !l.is_empty()) };
        let near = self.said.iter().filter_map(|w| Some((gap(&w.area, &[at[0], at[1], at[0], at[1]]), w, told(&w.h)?))).filter(|x| x.0 <= reach.min(1.0));
        if let Some((_, w, of)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            return Some((of, w.text.clone()));
        }
        let s = self.stand.as_ref()?;
        let p = [s.corner[0] + at[0] * s.k, s.corner[1] + at[1] * s.k];
        let index = crate::snap::PickIndex::build(scene_of(self.doc));
        let hits = crate::draw_ops::pick_in(self.doc, &index, &json!({"x": p[0], "y": p[1], "tol": reach * s.k})).ok()?;
        let hit = hits["hits"].as_array()?.iter().find_map(|h| told(h["h"].as_str()?));
        let of = hit.or_else(|| {
            // inside of a wall or of a pane of glass there is no line near
            let inside = index.scene.prims.iter().zip(&index.bbox).filter(|(_, b)| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]);
            let mut inside: Vec<(f64, &str)> = inside.map(|(q, b)| ((b[2] - b[0]) * (b[3] - b[1]), crate::scene_emit::prim_meta(q).h.as_str())).collect();
            inside.sort_by(|a, b| a.0.total_cmp(&b.0));
            // a wall that goes round a corner has a box as large as the house
            inside.into_iter().filter(|x| x.0 < 2500.0 * s.k * s.k).find_map(|x| told(x.1))
        })?;
        Some((of, String::new()))
    }

    /// The box of every element that has lines of its own here, in the drawing, and the outlines of those that are drawn as one,
    /// like walls that meet. Words, dimensions and hatches do not count.
    pub fn bodies(doc: &CadDocument) -> (HashMap<&str, Box4>, Vec<Shared<'_>>) {
        let mut own: HashMap<&str, Box4> = HashMap::new();
        let mut shared: Vec<Shared> = Vec::new();
        let mut alone: Vec<Shared> = Vec::new();
        let corners = |l: &acadrust::entities::LwPolyline| -> Vec<P2> { l.vertices.iter().map(|v| [v.location.x, v.location.y]).collect() };
        for e in doc.entities_in_block("*Model_Space") {
            if matches!(e, EntityType::Text(_) | EntityType::MText(_) | EntityType::Dimension(_) | EntityType::Hatch(_)) {
                continue;
            }
            let of = elements(e);
            match (of.as_slice(), e) {
                ([], _) => {}
                ([g], _) => {
                    let b = e.as_entity().bounding_box();
                    let to = own.entry(g).or_insert(NOTHING);
                    grow(to, [b.min.x, b.min.y]);
                    grow(to, [b.max.x, b.max.y]);
                    if let EntityType::LwPolyline(l) = e {
                        alone.push((of, corners(l)));
                    }
                }
                (_, EntityType::LwPolyline(l)) => shared.push((of, corners(l))),
                _ => {}
            }
        }
        // of what goes on in a shared outline the lines of its own are no more than a part: a room that it goes round
        let of: HashSet<&str> = shared.iter().flat_map(|s| s.0.iter().copied()).collect();
        own.retain(|g, _| !of.contains(g));
        shared.extend(alone.into_iter().filter(|s| of.contains(s.0[0])));
        (own, shared)
    }
}

/// Elements that are drawn as one, and the corners of their outline.
pub(crate) type Shared<'a> = (Vec<&'a str>, Vec<P2>);

/// How far two boxes are from each other; nothing where they meet.
fn gap(a: &Box4, b: &Box4) -> f64 {
    let d = |i: usize| (a[i] - b[i + 2]).max(b[i] - a[i + 2]).max(0.0);
    (d(0) * d(0) + d(1) * d(1)).sqrt()
}

fn rounded(b: &Box4) -> J {
    json!(b.map(|x| (x * 10.0).round() / 10.0))
}

/// Which place of which sheet leads where, and on which sheets each element of the model is.
pub(crate) fn map(pages: &[Page], links: &[Vec<Link>]) -> J {
    let of = |l: &Vec<Link>| l.iter().map(|l| json!({"box": rounded(&l.area), "to": l.to, "text": l.says, "there": l.there.as_ref().map(rounded)})).collect::<Vec<_>>();
    let mut shows: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in pages.iter().enumerate() {
        for g in p.doc.entities().flat_map(elements) {
            let on = shows.entry(g).or_default();
            if on.last() != Some(&i) {
                on.push(i);
            }
        }
    }
    json!({"sheets": pages.iter().zip(links).map(|(p, l)| json!({"file": p.file, "size": p.size(), "links": of(l)})).collect::<Vec<_>>(), "shows": shows})
}

/// The sheets that show an element, and where.
pub(crate) fn showing(pages: &[Page], guid: &str) -> J {
    let on: Vec<J> = pages.iter().enumerate().filter_map(|(i, p)| {
        let b = p.shows(guid);
        (!b.is_empty()).then(|| json!({"sheet": i, "file": p.file, "size": p.size(), "boxes": b.iter().map(rounded).collect::<Vec<_>>()}))
    }).collect();
    json!({"guid": guid, "sheets": on})
}
