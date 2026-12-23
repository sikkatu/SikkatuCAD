// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `find_text` and the edit `replace_text`: the words of a drawing, wherever they stand - TEXT, MTEXT, the attributes of
//! blocks, tables, leaders, the texts of dimensions and what is written inside blocks.
//!
//! Words are looked for as they are read on the sheet. A letter remembers where in the text of the file it comes from, so
//! `Room 12` is found in `{\fArial|b0;Room} \C1;12`, and a new word takes the place of the old one with its font and colour.
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::types::Handle;
use serde_json::{json, Value};

use crate::draw_ops::{key_of, parse_handle};
use crate::ifc_doc::ifc_edit::Touched;
use crate::ifc_doc::ApiErr;
use crate::refusal::Refusal;
use crate::scene::Prim;
use crate::snap::PickIndex;

/// The most places that one answer lists, and how many when the request does not say.
const MAX_HITS: usize = 10_000;
const HITS: usize = 1000;

/// What a letter on the sheet is written with in the file.
struct Letter {
    c: char,
    raw: Range<usize>,
}

/// The letters that are read on the sheet. `rich` is a text with formatting codes (MTEXT and what is written like it); in a
/// TEXT a backslash is a backslash.
fn letters(raw: &str, rich: bool) -> Vec<Letter> {
    let mut out: Vec<Letter> = Vec::with_capacity(raw.len());
    let mut i = 0;
    let mut high = None; // the first half of a letter that is written as two escapes
    while let Some(c) = raw[i..].chars().next() {
        let rest = &raw[i..];
        let mut put = |c: char, n: usize| {
            out.push(Letter { c, raw: i..i + n });
            n
        };
        let n = if let Some(u) = rest.strip_prefix("\\U+").and_then(|r| r.get(..4)).and_then(|h| u16::from_str_radix(h, 16).ok()) {
            match (high.take(), char::from_u32(u32::from(u))) {
                (_, Some(c)) => put(c, 7),
                (Some(h), None) => {
                    if let Some(Ok(c)) = char::decode_utf16([h, u]).next() {
                        out.push(Letter { c, raw: i - 7..i + 7 });
                    }
                    7
                }
                (None, None) => {
                    high = Some(u);
                    7
                }
            }
        } else if let Some(code) = rest.strip_prefix("%%") {
            match code.chars().next().map(|c| c.to_ascii_lowercase()) {
                Some('d') => put('°', 3),
                Some('c') => put('Ø', 3),
                Some('p') => put('±', 3),
                Some('%') => put('%', 3),
                Some('u' | 'o' | 'k') => 3,
                Some(d) if d.is_ascii_digit() => {
                    let n = code.bytes().take(3).take_while(u8::is_ascii_digit).count();
                    match code[..n].parse().ok().and_then(char::from_u32) {
                        Some(c) => put(c, 2 + n),
                        None => 2 + n,
                    }
                }
                _ => put('%', 1),
            }
        } else if rich && c == '\\' {
            let code = &rest[1..];
            match code.chars().next() {
                Some('P' | 'N' | 'X') => put('\n', 2),
                Some('~') => put(' ', 2),
                Some(c @ ('\\' | '{' | '}')) => put(c, 2),
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => 2,
                Some('S') => match code.find([';', '{', '}']).filter(|e| code.as_bytes()[*e] == b';') {
                    Some(end) => {
                        // one number over another: what is between them is read as a slash
                        for (k, c) in code[1..end].char_indices() {
                            let c = if matches!(c, '^' | '#') { '/' } else { c };
                            let at = i + 2 + k;
                            out.push(Letter { c, raw: at..at + code[1 + k..].chars().next().map_or(1, char::len_utf8) });
                        }
                        end + 2
                    }
                    None => 2,
                },
                Some(c) if c.is_ascii_alphabetic() => match code.find([';', '\\', '{', '}']).filter(|e| code.as_bytes()[*e] == b';') {
                    Some(end) => end + 2,
                    None => 2,
                },
                _ => 1,
            }
        } else if rich && (c == '{' || c == '}') {
            1
        } else {
            put(c, c.len_utf8())
        };
        i += n;
    }
    out
}

/// The same letter for a reader who looks for a word.
fn folded(c: char, case: bool) -> char {
    let c = match c {
        '\n' | '\t' | '\u{a0}' | '\u{202f}' => ' ',
        '⌀' | '∅' | 'ø' => 'Ø',
        '–' | '—' | '−' => '-',
        c => c,
    };
    if case {
        return c;
    }
    match c.to_lowercase().next().unwrap_or(c) {
        'ё' => 'е',
        c => c,
    }
}

/// What is looked for.
pub(crate) struct Words {
    needle: Vec<char>,
    case: bool,
    whole: bool,
}

impl Words {
    fn of(p: &Value, key: &str) -> Result<Words, ApiErr> {
        let flag = |k: &str| p.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        let text = p.get(key).and_then(|x| x.as_str()).filter(|t| !t.trim().is_empty());
        let text = text.ok_or_else(|| ApiErr::from(Refusal::bad("missing", format!("\"{key}\" is the text to look for")).param(key)))?;
        let case = flag("case");
        Ok(Words { needle: letters(text, false).iter().map(|l| folded(l.c, case)).collect(), case, whole: flag("whole_word") })
    }

    /// Where the words begin in a text, not over one another.
    fn places(&self, text: &[Letter]) -> Vec<usize> {
        let n = self.needle.len();
        let word = |i: Option<usize>| i.and_then(|i| text.get(i)).is_some_and(|l| l.c.is_alphanumeric());
        let mut out = Vec::new();
        let mut i = 0;
        while i + n <= text.len() {
            let same = self.needle.iter().zip(&text[i..]).all(|(a, b)| *a == folded(b.c, self.case));
            let alone = !self.whole || !(word(i.checked_sub(1)) || word(Some(i + n)));
            if same && alone {
                out.push(i);
                i += n;
            } else {
                i += 1;
            }
        }
        out
    }

    fn count(&self, raw: &str, rich: bool) -> usize {
        // most texts have not even the first letter
        self.places(&letters(raw, rich)).len()
    }

    /// The text with `new` in the place of the words, and in how many places; `None`: they are not in it.
    fn put(&self, raw: &str, rich: bool, new: &str) -> Option<(String, usize)> {
        let text = letters(raw, rich);
        let at = self.places(&text);
        if at.is_empty() {
            return None;
        }
        let new = if rich { mtext(new) } else { new.replace(['\r', '\n'], " ") };
        let mut out = String::with_capacity(raw.len() + at.len() * new.len());
        let mut end = 0;
        for i in &at {
            for (k, l) in text[*i..i + self.needle.len()].iter().enumerate() {
                out.push_str(&raw[end..l.raw.start]);
                if k == 0 {
                    out.push_str(&new);
                }
                end = l.raw.end;
            }
        }
        out.push_str(&raw[end..]);
        // a fraction that lost both its numbers
        let out = if rich { out.replace("\\S;", "") } else { out };
        Some((out, at.len()))
    }
}

/// A text of a person as MTEXT writes it.
fn mtext(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '{' | '}' => out.extend(['\\', c]),
            '\n' => out.push_str("\\P"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// A text of the drawing: the object that carries it, and which one of its attributes it is (old files give these no handles).
type Place = (Handle, Option<usize>);

/// As a request and an answer name it: `3A`, or `37#1` for the second attribute of the block reference `37`.
fn name_of(p: Place) -> String {
    match p.1 {
        Some(i) => format!("{}#{i}", key_of(p.0)),
        None => key_of(p.0),
    }
}

fn place_of(name: &str) -> Result<Place, ApiErr> {
    match name.split_once('#') {
        Some((h, i)) => {
            let i = i.parse().map_err(|_| ApiErr::from(Refusal::bad("bad_handle", format!("{name} is no text of a drawing"))))?;
            Ok((parse_handle(h)?, Some(i)))
        }
        None => Ok((parse_handle(name)?, None)),
    }
}

/// Every text that an object carries, with its place and whether it has formatting codes.
fn visit(e: &EntityType, f: &mut dyn FnMut(Place, &str, bool)) {
    let own = (e.common().handle, None);
    match e {
        EntityType::Text(t) => f(own, &t.value, false),
        EntityType::MText(t) => f(own, &t.value, true),
        EntityType::AttributeEntity(a) => f(own, &a.value, false),
        EntityType::AttributeDefinition(a) => f(own, &a.default_value, false),
        EntityType::Insert(i) => i.attributes.iter().enumerate().for_each(|(k, a)| f((own.0, Some(k)), &a.value, false)),
        EntityType::Dimension(d) => f(own, d.base().text_override().unwrap_or_default(), true),
        EntityType::MultiLeader(m) => f(own, &m.context.text_string, true),
        EntityType::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| f(own, c.text_value(), true)),
        _ => {}
    }
}

/// Puts new texts in: `f` answers with the new one, or `None` to leave it.
fn rewrite(e: &mut EntityType, f: &mut dyn FnMut(Place, &str, bool) -> Option<String>) {
    let own = (e.common().handle, None);
    let mut set = |h: Place, place: &mut String, rich: bool| {
        if let Some(new) = f(h, place, rich) {
            *place = new;
        }
    };
    match e {
        EntityType::Text(t) => set(own, &mut t.value, false),
        EntityType::MText(t) => set(own, &mut t.value, true),
        EntityType::AttributeEntity(a) => set(own, &mut a.value, false),
        EntityType::AttributeDefinition(a) => set(own, &mut a.default_value, false),
        EntityType::Insert(i) => i.attributes.iter_mut().enumerate().for_each(|(k, a)| set((own.0, Some(k)), &mut a.value, false)),
        EntityType::Dimension(d) => {
            let was = d.base().text_override().unwrap_or_default().to_string();
            if let Some(new) = f(own, &was, true) {
                d.base_mut().set_text_override(Some(new));
            }
        }
        EntityType::MultiLeader(m) => set(own, &mut m.context.text_string, true),
        EntityType::Table(t) => {
            for c in t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
                if let Some(new) = f(own, c.text_value(), true) {
                    c.set_text(&new);
                }
            }
        }
        _ => {}
    }
}

/// The objects inside the drawings that a dimension or a table keeps of itself (`*D12`, `*T3`): they show the text of their
/// owner and are no texts of their own.
fn shadows(doc: &CadDocument) -> HashSet<Handle> {
    let own = |n: &str| n.strip_prefix('*').is_some_and(|r| r.starts_with(['D', 'd', 'T', 't']) && r[1..].bytes().all(|b| b.is_ascii_digit()));
    doc.block_records.iter().filter(|b| own(&b.name)).flat_map(|b| b.entity_handles.iter().copied()).collect()
}

/// Whose text a text of the scene is; `h` is its path, `37/3A` for the object `3A` in the block reference `37`.
fn whose(doc: &CadDocument, h: &str, shown: &str) -> Option<Place> {
    let mut path = h.rsplit('/');
    let own = path.next().and_then(|h| parse_handle(h).ok());
    if let Some(e) = own.and_then(|h| doc.get_entity(h)) {
        return Some((e.common().handle, None));
    }
    let owner = path.next().and_then(|h| parse_handle(h).ok())?;
    let EntityType::Insert(i) = doc.get_entity(owner)? else { return None };
    let named = |a: &acadrust::entities::AttributeEntity| own.is_some_and(|h| !h.is_null() && h == a.common.handle);
    let reads = |a: &acadrust::entities::AttributeEntity| crate::scene_build::plain_text(&a.value) == shown;
    let k = i.attributes.iter().position(named).or_else(|| i.attributes.iter().position(reads))?;
    Some((owner, Some(k)))
}

/// `find_text {text, case?, whole_word?, limit?, hidden_layers?}`: where the words stand on the sheet. A text of a block is
/// found in every place where the block stands. `elsewhere` counts the objects with these words that the sheet does not
/// show: on paper layouts, on hidden layers, in blocks that stand nowhere.
pub(crate) fn find(doc: &CadDocument, idx: &PickIndex, v: &Value) -> Result<Value, ApiErr> {
    let words = Words::of(v, "text")?;
    let limit = v.get("limit").and_then(|x| x.as_u64()).map_or(HITS, |n| (n as usize).clamp(1, MAX_HITS));
    let hidden: HashSet<&str> = crate::draw_ops::hidden_layers(&idx.scene, v).into_iter().collect();
    let shadows = shadows(doc);
    // the texts with the words: how often, and how it reads
    let mut with: HashMap<Place, (usize, String)> = HashMap::new();
    for e in doc.entities().filter(|e| !shadows.contains(&e.common().handle)) {
        visit(e, &mut |h, raw, rich| {
            let n = words.count(raw, rich);
            if n > 0 {
                let text: String = letters(raw, rich).iter().map(|l| l.c).collect();
                let x = with.entry(h).or_default();
                x.0 += n;
                if x.1.is_empty() {
                    x.1 = text;
                }
            }
        });
    }
    let mut hits: Vec<Value> = Vec::new();
    let (mut count, mut places) = (0, 0);
    let mut seen: HashSet<Place> = HashSet::new();
    let mut last: Option<(&str, bool)> = None;
    for (i, prim) in idx.scene.prims.iter().enumerate() {
        let Prim::Text { meta: m, s, .. } = prim else {
            last = None;
            continue;
        };
        if hidden.contains(m.l.as_str()) {
            continue;
        }
        let b = idx.bbox[i];
        if let Some((_, listed)) = last.filter(|(h, _)| *h == m.h) {
            // one more row of the same text
            if let (true, Some(x)) = (listed, hits.last_mut()) {
                let was: Vec<f64> = x["bbox"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                if let [x0, y0, x1, y1] = was[..] {
                    x["bbox"] = json!([x0.min(b[0]), y0.min(b[1]), x1.max(b[2]), y1.max(b[3])]);
                }
            }
            continue;
        }
        let part = whose(doc, &m.h, s);
        let (n, text, measured) = match part.and_then(|h| with.get(&h).map(|x| (h, x))) {
            Some((h, (n, text))) => {
                seen.insert(h);
                (*n, text.clone(), false)
            }
            // the number of a dimension is written by the program, and people look for it too
            None if m.ty == "DIMENSION" => (words.count(s, false), s.clone(), true),
            None => (0, String::new(), false),
        };
        if n == 0 {
            last = None;
            continue;
        }
        count += n;
        places += 1;
        let listed = hits.len() < limit;
        last = Some((&m.h, listed));
        if listed {
            let base = m.h.split('/').next().unwrap_or(&m.h);
            let mut x = json!({"h": base, "part": part.map(name_of), "ty": m.ty, "layer": m.l, "text": text, "n": n, "bbox": b});
            if measured {
                x["measured"] = json!(true);
            }
            hits.push(x);
        }
    }
    let elsewhere = with.keys().filter(|h| !seen.contains(h)).count();
    Ok(json!({"count": count, "places": places, "elsewhere": elsewhere, "hits": hits, "truncated": places > hits.len()}))
}

/// `replace_text {text, with, case?, whole_word?, only?}`: other words in the place of these in all the drawing, one step of
/// the history. `only` names the texts to change (`part` of the places that `find_text` gave). Texts on locked layers stay
/// and are counted.
pub(crate) fn replace(doc: &mut CadDocument, p: &Value) -> Result<Touched, ApiErr> {
    let words = Words::of(p, "text")?;
    let new = p.get("with").and_then(|x| x.as_str());
    let new = new.ok_or_else(|| ApiErr::from(Refusal::bad("missing", "params need \"with\" (the new text; it may be empty)").param("params.with")))?;
    let only: Option<HashSet<Place>> = match p.get("only").and_then(|x| x.as_array()) {
        Some(list) => Some(list.iter().filter_map(|h| h.as_str()).map(place_of).collect::<Result<_, _>>()?),
        None => None,
    };
    let locked: HashSet<String> = doc.layers.iter().filter(|l| l.is_locked()).map(|l| l.name.clone()).collect();
    let shadow = shadows(doc);
    let mut todo: Vec<Handle> = Vec::new();
    let (mut count, mut on_locked) = (0, 0);
    for e in doc.entities().filter(|e| !shadow.contains(&e.common().handle)) {
        let mut n = 0;
        visit(e, &mut |h, raw, rich| {
            if only.as_ref().is_none_or(|o| o.contains(&h)) {
                n += words.count(raw, rich);
            }
        });
        if n > 0 && locked.contains(&e.common().layer) {
            on_locked += 1;
        } else if n > 0 {
            count += n;
            todo.push(e.common().handle);
        }
    }
    if todo.is_empty() {
        let r = if on_locked > 0 { Refusal::bad("layer_locked", "these texts lie on locked layers") } else { Refusal::bad("nothing_there", "no text has these words") };
        return Err(r.into());
    }
    let mut t = Touched::default();
    for h in todo {
        let Some(e) = doc.get_entity_mut(h) else { continue };
        rewrite(e, &mut |own, raw, rich| {
            let asked = only.as_ref().is_none_or(|o| o.contains(&own));
            asked.then(|| words.put(raw, rich, new)).flatten().map(|x| x.0)
        });
        // the drawing that a dimension or a table keeps of itself shows the new words too
        let block = match e {
            EntityType::Dimension(d) => Some(d.base().block_name.clone()),
            _ => None,
        };
        let parts = block.and_then(|b| doc.block_records.get(&b)).map(|r| r.entity_handles.clone()).unwrap_or_default();
        for part in parts.into_iter().filter(|h| shadow.contains(h)) {
            if let Some(e) = doc.get_entity_mut(part) {
                rewrite(e, &mut |_, raw, rich| words.put(raw, rich, new).map(|x| x.0));
            }
        }
        crate::sketch_edit::renamed(doc, h);
        t.changed.push(key_of(h));
    }
    t.info.insert("replaced".into(), json!(count));
    t.info.insert("locked".into(), json!(on_locked));
    Ok(t)
}

/// The words of a scene's object, for a test.
#[cfg(test)]
fn read(raw: &str, rich: bool) -> String {
    letters(raw, rich).iter().map(|l| l.c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str, case: bool, whole: bool) -> Words {
        Words::of(&json!({"text": text, "case": case, "whole_word": whole}), "text").unwrap()
    }

    #[test]
    fn a_text_is_read_as_on_the_sheet() {
        assert_eq!(read("{\\fArial|b0|i0;Room} \\C1;1\\C2;2\\PNext\\~one", true), "Room 12\nNext one");
        assert_eq!(read("%%c20 %%D %%P0.5 %%uline%%u 100%%% %%176", false), "Ø20 ° ±0.5 line 100% °");
        assert_eq!(read("\\U+00B0C \\U+D83D\\U+DE00 C:\\Pipes", false), "°C 😀 C:\\Pipes");
        assert_eq!(read("a\\S1^2;b \\\\ \\{x\\} \\Lu\\l \\H2.5x;h", true), "a1/2b \\ {x} u h");
        assert_eq!(read("\\", true) + &read("%%", false), "%%");
    }

    #[test]
    fn a_word_is_found_whatever_its_letters_wear() {
        assert_eq!(words("room 12", false, false).count("{\\fArial|b0|i0;Room} \\C1;1\\C2;2", true), 1);
        assert_eq!(words("Room", true, false).count("ROOM room Room", false), 1);
        assert_eq!(words("щёткА", false, false).count("ЩЕТКА, щётка", false), 2);
        assert_eq!(words("%%c20", false, false).count("⌀20 Ø200", false), 2);
        assert_eq!(words("Ø20", false, true).count("⌀20 Ø200", false), 1);
        assert_eq!(words("aa", false, false).count("aaaaa", false), 2);
        assert_eq!(words("2 3", false, false).count("1 2\\P3 4", true), 1, "a new row is a space between words");
    }

    #[test]
    fn a_new_word_keeps_the_dress_of_the_old_one() {
        let put = |a: &str, b: &str, raw: &str, rich: bool| words(a, false, false).put(raw, rich, b).map(|x| x.0);
        assert_eq!(put("room 12", "Hall 7", "{\\fArial|b0;Room} \\C1;1\\C2;2\\Pend", true).unwrap(), "{\\fArial|b0;Hall 7}\\C1;\\C2;\\Pend");
        assert_eq!(put("a", "{b}\\c\nd", "xay", true).unwrap(), "x\\{b\\}\\\\c\\Pdy");
        assert_eq!(put("a", "b\nc", "xay", false).unwrap(), "xb cy");
        assert_eq!(put("d20", "", "%%cd20%%d", false).unwrap(), "%%c%%d");
        assert_eq!(put("1/2", "0.5", "a\\S1^2;b", true).unwrap(), "a\\S0.5;b");
        assert_eq!(put("nothing", "x", "text", false), None);
        // the new word holds the old one: it is put in once
        assert_eq!(put("12", "1212", "12 12", false).unwrap(), "1212 1212");
    }
}
