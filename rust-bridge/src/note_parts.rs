// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The parts of a note besides its text (`notes.rs`): where it is on a drawing, who has to see to it and by when, what was
//! answered, the photographs and the spoken words. They are kept where BCF 2.1 has a place for each, so another program
//! finds them too; the markup of a topic is changed in place and what is not ours stays as it was.
//!
//! A note on a drawing looks straight down on its place (`OrthogonalCamera`, metres), and what is drawn around the place
//! are the `Lines` of the viewpoint. `Header/File` names the drawing, and its `Reference` says which layout the place is on
//! and how many millimetres a unit of the drawing had when the note was written: the unit may be set right later.

use serde_json::{json, Value};

use crate::notes::{esc, inner, unesc, xyz};
use crate::refusal::Refusal;
use crate::view::ApiErr;

/// The place of a note on a drawing, in units of the drawing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub at: [f64; 2],
    /// The layout that the place is on; `None`: the model.
    pub sheet: Option<String>,
    /// What is drawn there: a cloud, an arrow, a line of the hand, all as straight pieces.
    pub lines: Vec<[f64; 4]>,
    /// Millimetres to a unit.
    pub unit: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Comment {
    pub author: String,
    pub date: String,
    pub text: String,
}

/// A file of the topic and what is said of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Attached {
    pub file: String,
    pub said: String,
}

fn bad(reason: &'static str, param: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).param(param).into()
}

// ------------------------------------------------------------------------------------------ the elements of a markup

/// An element among its brothers: its name, and where it begins, its content begins and ends, and it ends.
pub(crate) struct Element {
    pub name: String,
    pub start: usize,
    pub body: [usize; 2],
    pub end: usize,
}

/// Where a tag ends that begins at `at`: past its `>`. A `>` in quotes is none.
fn tag_end(x: &str, at: usize) -> usize {
    let mut quote = None;
    for (i, c) in x[at..].char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return at + i + 1,
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    x.len()
}

/// The elements directly in `x[from..to]`.
pub(crate) fn children(x: &str, from: usize, to: usize) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    let mut open: Vec<Element> = Vec::new();
    let mut i = from;
    while let Some(at) = x[i..to].find('<').map(|k| i + k) {
        let skip = |until: &str| x[at..to].find(until).map_or(to, |k| at + k + until.len());
        if x[at..].starts_with("<!--") {
            i = skip("-->");
            continue;
        }
        if x[at..].starts_with("<![CDATA[") {
            i = skip("]]>");
            continue;
        }
        let end = tag_end(x, at).min(to);
        i = end;
        let tag = x[at + 1..end].trim_end_matches('>');
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(mut e) = open.pop_if(|e| e.name == name.trim()) {
                e.body[1] = at;
                e.end = end;
                if open.is_empty() {
                    out.push(e);
                }
            }
            continue;
        }
        let name: String = tag.chars().take_while(|c| !c.is_whitespace() && *c != '/').collect();
        let e = Element { name, start: at, body: [end, end], end };
        if !tag.ends_with('/') {
            open.push(e);
        } else if open.is_empty() {
            out.push(e);
        }
    }
    out
}

/// The content of the markup, of its header or of its topic.
pub(crate) fn within(x: &str, path: &[&str]) -> Option<[usize; 2]> {
    let mut r = [0, x.len()];
    for name in path {
        r = children(x, r[0], r[1]).into_iter().find(|e| e.name == *name)?.body;
    }
    Some(r)
}

fn all(x: &str, path: &[&str], name: &str) -> Vec<Element> {
    within(x, path).map(|r| children(x, r[0], r[1])).unwrap_or_default().into_iter().filter(|e| e.name == name).collect()
}

/// The text of a child of the topic itself, not of what lies deeper in it.
pub(crate) fn topic_text(x: &str, name: &str) -> Option<String> {
    all(x, &["Markup", "Topic"], name).first().map(|e| unesc(x[e.body[0]..e.body[1]].trim()))
}

/// The order that BCF 2.1 wants the children of a topic in.
const TOPIC: [&str; 16] = [
    "ReferenceLink", "Title", "Priority", "Index", "Labels", "CreationDate", "CreationAuthor", "ModifiedDate", "ModifiedAuthor", "DueDate", "AssignedTo", "Stage",
    "Description", "BimSnippet", "DocumentReference", "RelatedTopic",
];

/// The markup with one more child in its topic, at its place.
fn topic_add(x: &str, name: &str, element: &str) -> String {
    let Some(r) = within(x, &["Markup", "Topic"]) else { return x.to_string() };
    let rank = |n: &str| TOPIC.iter().position(|t| *t == n).unwrap_or(TOPIC.len());
    let before = children(x, r[0], r[1]).into_iter().rfind(|e| rank(&e.name) <= rank(name));
    let at = before.map_or(r[0], |e| e.end);
    format!("{}\n    {element}{}", &x[..at], &x[at..])
}

/// The markup with this text in a child of its topic; none takes the child out.
pub(crate) fn topic_set(x: &str, name: &str, value: &str) -> String {
    let there = all(x, &["Markup", "Topic"], name).into_iter().next();
    let element = format!("<{name}>{}</{name}>", esc(value));
    match there {
        Some(e) if value.is_empty() => format!("{}{}", x[..e.start].trim_end(), &x[e.end..]),
        Some(e) => format!("{}{element}{}", &x[..e.start], &x[e.end..]),
        None if value.is_empty() => x.to_string(),
        None => topic_add(x, name, &element),
    }
}

/// What a topic is labelled with.
pub(crate) fn labels(x: &str) -> Vec<String> {
    all(x, &["Markup", "Topic"], "Labels").iter().map(|e| unesc(x[e.body[0]..e.body[1]].trim())).filter(|l| !l.is_empty()).collect()
}

/// The markup with these labels and no others.
pub(crate) fn labelled(x: &str, labels: &[String]) -> String {
    let mut m = x.to_string();
    while let Some(e) = all(&m, &["Markup", "Topic"], "Labels").into_iter().next() {
        m = format!("{}{}", m[..e.start].trim_end(), &m[e.end..]);
    }
    labels.iter().fold(m, |m, l| topic_add(&m, "Labels", &format!("<Labels>{}</Labels>", esc(l))))
}

/// The markup with an element at its end, or before the first `before`.
fn markup_add(x: &str, element: &str, before: Option<&str>) -> String {
    let Some(r) = within(x, &["Markup"]) else { return x.to_string() };
    let first = before.and_then(|b| children(x, r[0], r[1]).into_iter().find(|e| e.name == b));
    match first {
        Some(e) => format!("{}{element}\n  {}", &x[..e.start], &x[e.start..]),
        None => format!("{}\n  {element}\n{}", x[..r[1]].trim_end(), &x[r[1]..]),
    }
}

pub(crate) fn add_comment(x: &str, guid: &str, c: &Comment) -> String {
    let e = format!("<Comment Guid=\"{guid}\">\n    <Date>{}</Date>\n    <Author>{}</Author>\n    <Comment>{}</Comment>\n  </Comment>", esc(&c.date), esc(&c.author), esc(&c.text));
    markup_add(x, &e, Some("Viewpoints"))
}

pub(crate) fn add_photo(x: &str, guid: &str, file: &str) -> String {
    let n = all(x, &["Markup"], "Viewpoints").len();
    markup_add(x, &format!("<Viewpoints Guid=\"{guid}\">\n    <Snapshot>{}</Snapshot>\n    <Index>{n}</Index>\n  </Viewpoints>", esc(file)), None)
}

pub(crate) fn add_document(x: &str, guid: &str, d: &Attached) -> String {
    let said = if d.said.is_empty() { String::new() } else { format!("<Description>{}</Description>", esc(&d.said)) };
    topic_add(x, "DocumentReference", &format!("<DocumentReference Guid=\"{guid}\" isExternal=\"false\"><ReferencedDocument>{}</ReferencedDocument>{said}</DocumentReference>", esc(&d.file)))
}

/// The markup without what names this file of the topic.
pub(crate) fn drop_file(x: &str, file: &str) -> String {
    let names = |e: &Element| ["Snapshot", "ReferencedDocument"].iter().any(|t| inner(&x[e.start..e.end], t).as_deref().map(bare) == Some(file));
    let gone = all(x, &["Markup"], "Viewpoints").into_iter().chain(all(x, &["Markup", "Topic"], "DocumentReference")).find(names);
    gone.map_or_else(|| x.to_string(), |e| format!("{}{}", x[..e.start].trim_end(), &x[e.end..]))
}

pub(crate) fn comments(x: &str) -> Vec<Comment> {
    let of = |b: &str, t: &str| inner(b, t).unwrap_or_default();
    all(x, &["Markup"], "Comment")
        .iter()
        .map(|e| &x[e.body[0]..e.body[1]])
        .map(|b| Comment { author: of(b, "Author"), date: of(b, "Date"), text: of(b, "Comment") })
        .filter(|c| !c.text.trim().is_empty())
        .collect()
}

/// The name of a file without the folders before it.
fn bare(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The pictures of a topic besides the one of its first viewpoint.
pub(crate) fn photos(x: &str) -> Vec<String> {
    let shots = all(x, &["Markup"], "Viewpoints");
    let first = shots.iter().position(|e| inner(&x[e.start..e.end], "Viewpoint").is_some());
    shots.iter().enumerate().filter(|(i, _)| Some(*i) != first).filter_map(|(_, e)| inner(&x[e.start..e.end], "Snapshot")).filter(|s| !s.is_empty()).map(|s| bare(&s).to_string()).collect()
}

/// The picture of the first viewpoint: the view itself.
pub(crate) fn view_picture(x: &str) -> Option<String> {
    let shots = all(x, &["Markup"], "Viewpoints");
    let first = shots.iter().find(|e| inner(&x[e.start..e.end], "Viewpoint").is_some())?;
    inner(&x[first.start..first.end], "Snapshot").filter(|s| !s.is_empty())
}

pub(crate) fn documents(x: &str) -> Vec<Attached> {
    let of = |b: &str, t: &str| inner(b, t).unwrap_or_default();
    all(x, &["Markup", "Topic"], "DocumentReference")
        .iter()
        .map(|e| &x[e.body[0]..e.body[1]])
        .map(|b| Attached { file: bare(&of(b, "ReferencedDocument")).to_string(), said: of(b, "Description") })
        .filter(|d| !d.file.is_empty())
        .collect()
}

pub(crate) fn is_sound(file: &str) -> bool {
    matches!(ending(file).as_str(), "m4a" | "mp4" | "aac" | "mp3" | "ogg" | "opus" | "wav" | "3gp" | "amr")
}

pub(crate) fn is_picture(file: &str) -> bool {
    matches!(ending(file).as_str(), "jpg" | "jpeg" | "png")
}

pub(crate) fn ending(file: &str) -> String {
    file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------ the place on a drawing

fn escaped(s: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
    s.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn unescaped(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The header of a markup that says which drawing the note is on.
pub(crate) fn header(drawing: &str, date: &str, spot: &Spot) -> String {
    let mut r = format!("{}#unit={}", escaped(drawing), spot.unit);
    if let Some(s) = &spot.sheet {
        r += &format!("&layout={}", escaped(s));
    }
    format!("  <Header>\n    <File isExternal=\"true\">\n      <Filename>{}</Filename>\n      <Date>{}</Date>\n      <Reference>{}</Reference>\n    </File>\n  </Header>\n", esc(drawing), esc(date), esc(&r))
}

/// The view of a viewpoint: straight down on the place, and what is drawn there.
pub(crate) fn view_of(spot: &Spot) -> String {
    let m = spot.unit / 1000.0;
    let p = |x: f64, y: f64, z: f64| format!("<X>{}</X><Y>{}</Y><Z>{z}</Z>", x * m, y * m);
    let mut high = 5.0f64;
    for l in &spot.lines {
        for (x, y) in [(l[0], l[1]), (l[2], l[3])] {
            high = high.max(2.4 * m * (x - spot.at[0]).abs().max((y - spot.at[1]).abs()));
        }
    }
    let mut x = format!(
        "  <OrthogonalCamera>\n    <CameraViewPoint>{}</CameraViewPoint>\n    <CameraDirection><X>0</X><Y>0</Y><Z>-1</Z></CameraDirection>\n    <CameraUpVector><X>0</X><Y>1</Y><Z>0</Z></CameraUpVector>\n    <ViewToWorldScale>{high}</ViewToWorldScale>\n  </OrthogonalCamera>\n",
        p(spot.at[0], spot.at[1], 10.0)
    );
    if !spot.lines.is_empty() {
        x += "  <Lines>\n";
        for l in &spot.lines {
            x += &format!("    <Line><StartPoint>{}</StartPoint><EndPoint>{}</EndPoint></Line>\n", p(l[0], l[1], 0.0), p(l[2], l[3], 0.0));
        }
        x += "  </Lines>\n";
    }
    x
}

/// The place that a topic names on a drawing. `unit`: of the drawing that is open, for a note that another program wrote.
pub(crate) fn spot_of(markup: &str, view: &str, unit: f64) -> Option<Spot> {
    let file = within(markup, &["Markup", "Header", "File"]).map(|r| &markup[r[0]..r[1]]).unwrap_or("");
    let named = inner(file, "Filename").unwrap_or_default();
    if !matches!(ending(&named).as_str(), "dxf" | "dwg") {
        return None;
    }
    let camera = within(view, &["VisualizationInfo", "OrthogonalCamera"]).map(|r| &view[r[0]..r[1]])?;
    let reference = inner(file, "Reference").unwrap_or_default();
    let said = |key: &str| reference.split_once('#').and_then(|(_, f)| f.split('&').find_map(|p| p.strip_prefix(key)?.strip_prefix('=').map(unescaped)));
    let unit = said("unit").and_then(|u| u.parse::<f64>().ok()).filter(|u| u.is_finite() && *u > 0.0).unwrap_or(unit);
    let k = 1000.0 / unit;
    let at = xyz(camera, "CameraViewPoint")?;
    let lines = all(view, &["VisualizationInfo", "Lines"], "Line")
        .iter()
        .map(|e| &view[e.body[0]..e.body[1]])
        .filter_map(|l| {
            let (a, b) = (xyz(l, "StartPoint")?, xyz(l, "EndPoint")?);
            Some([a[0] * k, a[1] * k, b[0] * k, b[1] * k])
        })
        .collect();
    Some(Spot { at: [at[0] * k, at[1] * k], sheet: said("layout"), lines, unit })
}

/// The handles of the entities that a viewpoint names.
pub(crate) fn handles_of(view: &str) -> Vec<String> {
    all(view, &["VisualizationInfo", "Components", "Selection"], "Component").iter().filter_map(|e| inner(&view[e.body[0]..e.body[1]], "AuthoringToolId")).filter(|h| !h.is_empty()).collect()
}

fn point(v: &Value, param: &str) -> Result<[f64; 2], ApiErr> {
    let c: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect()).unwrap_or_default();
    if c.len() < 2 { Err(bad("bad_point", param, format!("\"{param}\" is a point [x, y] of the drawing"))) } else { Ok([c[0], c[1]]) }
}

/// The place that a request gives: `at`, `sheet`, `shapes`.
pub(crate) fn spot_asked(v: &Value, unit: f64) -> Result<Option<Spot>, ApiErr> {
    let Some(at) = v.get("at").filter(|a| !a.is_null()) else { return Ok(None) };
    let sheet = v.get("sheet").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let mut lines = Vec::new();
    for s in v.get("shapes").and_then(Value::as_array).into_iter().flatten() {
        let points: Vec<[f64; 2]> = s["points"].as_array().into_iter().flatten().map(|p| point(p, "shapes")).collect::<Result<_, _>>()?;
        let kind = s["kind"].as_str().unwrap_or("line");
        if points.len() < 2 {
            return Err(bad("bad_point", "shapes", format!("a {kind} needs two points at least")));
        }
        let path = match kind {
            "line" => points,
            "arrow" => arrow(&points),
            "box" => frame(&points).to_vec(),
            "cloud" => cloud(&points),
            k => return Err(bad("no_such_value", "shapes", format!("a shape is a line, an arrow, a box or a cloud, not {k}"))),
        };
        lines.extend(path.windows(2).map(|w| [w[0][0], w[0][1], w[1][0], w[1][1]]));
    }
    if lines.len() > 20_000 {
        return Err(bad("too_many", "shapes", "more than 20000 pieces are drawn at one note"));
    }
    Ok(Some(Spot { at: point(at, "at")?, sheet, lines, unit }))
}

/// A line of the hand with a head at its end: the path goes to the tip, to one side and back, and to the other.
fn arrow(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = p.to_vec();
    let tip = p[p.len() - 1];
    let long: f64 = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    // from where the head looks: a little before the tip, so a hand that shakes there does not turn it
    let head = long * 0.18;
    let from = p.iter().rev().find(|q| (q[0] - tip[0]).hypot(q[1] - tip[1]) >= head * 0.8).copied().unwrap_or(p[0]);
    let back = (from[1] - tip[1]).atan2(from[0] - tip[0]);
    let side = |a: f64| [tip[0] + head * (back + a).cos(), tip[1] + head * (back + a).sin()];
    out.extend([side(0.42), tip, side(-0.42)]);
    out
}

/// The box around the points, once round.
fn frame(p: &[[f64; 2]]) -> [[f64; 2]; 5] {
    let b = p.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]);
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]], [b[0], b[1]]]
}

/// The cloud that a draughtsman draws around a change: arcs along a box (of two points) or along a line of the hand that is
/// closed. They look outwards.
fn cloud(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut path = if p.len() == 2 { frame(p).to_vec() } else { p.to_vec() };
    if path[0] != path[path.len() - 1] {
        path.push(path[0]);
    }
    let area: f64 = path.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum();
    if area < 0.0 {
        path.reverse(); // so that outwards is always to the right
    }
    let sides: Vec<f64> = path.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    let round: f64 = sides.iter().sum();
    let count: f64 = 16.0;
    let chord = round / count;
    // the ends of the arcs: whole ones on every side of a box, evenly along a line of the hand
    let mut ends = vec![path[0]];
    if p.len() == 2 {
        for (w, l) in path.windows(2).zip(&sides) {
            let n = (l / chord).round().max(1.0) as usize;
            ends.extend((1..=n).map(|i| i as f64 / n as f64).map(|t| [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]));
        }
    } else {
        let (mut gone, mut next) = (0.0, chord);
        for (w, l) in path.windows(2).zip(&sides) {
            while next <= gone + l + 1e-9 * round && ends.len() < count as usize {
                let t = ((next - gone) / l).clamp(0.0, 1.0);
                ends.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
                next += chord;
            }
            gone += l;
        }
        ends.push(path[0]);
    }
    let mut out = vec![ends[0]];
    for w in ends.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        for i in 1..=6 {
            let t = i as f64 / 6.0;
            let up = 0.42 * (std::f64::consts::PI * t).sin();
            out.push([a[0] + dx * t + dy * up, a[1] + dy * t - dx * up]);
        }
        *out.last_mut().expect("six of them") = b;
    }
    out
}

pub(crate) fn spot_json(s: &Spot) -> Value {
    json!({"at": s.at, "sheet": s.sheet, "lines": s.lines})
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "<?xml version=\"1.0\"?>\n<Markup>\n  <Topic Guid=\"t\">\n    <Title>A</Title>\n    <CreationDate>d</CreationDate>\n    <CreationAuthor>a</CreationAuthor>\n    <DocumentReference isExternal=\"false\"><ReferencedDocument>../x &gt;.pdf</ReferencedDocument><Description>of the document</Description></DocumentReference>\n  </Topic>\n  <Comment Guid=\"c\"><Date>1</Date><Author>me</Author><Comment>first</Comment></Comment>\n  <Viewpoints Guid=\"v\"><Viewpoint>viewpoint.bcfv</Viewpoint><Snapshot>snapshot.png</Snapshot></Viewpoints>\n</Markup>\n";

    #[test]
    fn a_child_of_the_topic_is_not_one_of_its_documents() {
        assert_eq!(topic_text(M, "Description"), None);
        let m = topic_set(M, "Description", "of <the> topic");
        assert_eq!(topic_text(&m, "Description").as_deref(), Some("of <the> topic"));
        assert!(m.find("<Description>of &lt;").unwrap() < m.find("<DocumentReference").unwrap(), "{m}");
        assert_eq!(documents(&m), [Attached { file: "x >.pdf".into(), said: "of the document".into() }]);
        assert_eq!(topic_set(&m, "Description", ""), M);
        let due = topic_set(&topic_set(M, "AssignedTo", "Eva"), "DueDate", "2027-01-01T00:00:00Z");
        assert!(due.find("<CreationAuthor>").unwrap() < due.find("<DueDate>").unwrap() && due.find("<DueDate>").unwrap() < due.find("<AssignedTo>").unwrap(), "{due}");
        assert_eq!(topic_text(&topic_set(&due, "AssignedTo", "Li"), "AssignedTo").as_deref(), Some("Li"));
    }

    #[test]
    fn what_is_added_can_be_read_and_taken_out() {
        let c = Comment { author: "Eva".into(), date: "2".into(), text: "second & last".into() };
        let m = add_comment(M, "c2", &c);
        assert_eq!(comments(&m).last(), Some(&c));
        assert_eq!(comments(&m).len(), 2);
        assert!(m.rfind("<Comment ").unwrap() < m.find("<Viewpoints").unwrap(), "{m}");
        let p = add_photo(&m, "p", "photo-1.jpg");
        assert_eq!(photos(&p), ["photo-1.jpg"]);
        assert_eq!(view_picture(&p).as_deref(), Some("snapshot.png"));
        assert_eq!(drop_file(&p, "photo-1.jpg"), m);
        let v = add_document(&p, "d", &Attached { file: "voice-1.m4a".into(), said: "0:07".into() });
        assert_eq!(documents(&v)[1], Attached { file: "voice-1.m4a".into(), said: "0:07".into() });
        assert_eq!(drop_file(&v, "voice-1.m4a"), p);
    }

    #[test]
    fn a_place_comes_back_to_where_it_was() {
        let spot = Spot { at: [1234.5678, -0.25], sheet: Some("Лист 1 & 2".into()), lines: vec![[0.0, 1.0, 2.0, 3.5]], unit: 10.0 };
        let m = format!("<Markup>\n{}</Markup>", header("План 1.dxf", "d", &spot));
        let v = format!("<VisualizationInfo>{}</VisualizationInfo>", view_of(&spot));
        // the unit of the drawing was set to metres since
        let back = spot_of(&m, &v, 1000.0).unwrap();
        assert_eq!(back.sheet, spot.sheet);
        assert_eq!(back.unit, 10.0);
        assert!((back.at[0] - spot.at[0]).abs() < 1e-9 && (back.at[1] - spot.at[1]).abs() < 1e-9 && (back.lines[0][3] - 3.5).abs() < 1e-9, "{back:?}");
        assert_eq!(spot_of(&m.replace(".dxf", ".ifc"), &v, 1.0), None);
    }

    #[test]
    fn a_cloud_looks_outwards_whichever_way_it_was_drawn() {
        for p in [vec![[0.0, 0.0], [40.0, 20.0]], vec![[40.0, 20.0], [0.0, 0.0]], vec![[0.0, 0.0], [0.0, 20.0], [40.0, 20.0], [40.0, 0.0]], vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]] {
            let c = cloud(&p);
            assert_eq!(c.first(), c.last());
            assert!(c.iter().all(|q| !(q[0] > 0.5 && q[0] < 39.5 && q[1] > 0.5 && q[1] < 19.5)), "{p:?} {c:?}");
            assert!(c.iter().any(|q| q[0] < -1.0) && c.iter().any(|q| q[1] > 21.0));
        }
    }

    #[test]
    fn an_arrow_has_its_head_at_the_end() {
        let a = arrow(&[[0.0, 0.0], [10.0, 0.0]]);
        assert_eq!(a[1], [10.0, 0.0]);
        assert_eq!(a[3], [10.0, 0.0]);
        assert!(a[2][0] < 9.0 && a[4][0] < 9.0 && a[2][1] * a[4][1] < 0.0, "{a:?}");
    }
}
