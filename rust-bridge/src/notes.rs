// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C19: notes on a model, kept beside it in BCF 2.1 (`NAME.bcf`, a zip), so that a BIM program reads them and its
//! own come back. A note (a BCF topic) has a title, a text, an author, a time, a status (`open` or `resolved`), the
//! GlobalIds of its elements and a camera (`position`, `direction`, `up`, `fov`).
//!
//!  - `notes {status?}`: the notes of the model or of the drawing;
//!  - `add_note {text, title?, author?, guids?, camera?}`, `resolve_note {guid}`, `delete_note {guid}`;
//!  - on a drawing `add_note` has a place instead of a camera (`at`, `sheet`, `shapes`, `handles`); a note of either has who
//!    sees to it, by when, answers, photographs and spoken words (`assigned`, `due`, `priority`, `photos`, `voice`), which
//!    `edit_note` changes later and `note_file` gives out (`note_parts.rs`);
//!  - `model_check` and `mep_check` with `as_notes: true` turn their findings into notes;
//!  - the passport of a save (`*.json`) names the notes resolved in this session (`notes_closed`).
//!
//! The file is read and written whole on each change; topics of other programs are kept as they are, only the
//! fields named above are read.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::note_parts::{self as parts, Attached, Comment, Spot};
use crate::view::ApiErr;

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

/// The notes resolved per model file in this process: for the passport.
static CLOSED: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);

pub fn closed_for(path: &str) -> Vec<String> {
    CLOSED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(path).cloned()).unwrap_or_default()
}

fn closed_add(path: &str, guid: &str) {
    let mut g = CLOSED.lock().unwrap_or_else(|e| e.into_inner());
    let list = g.get_or_insert_with(HashMap::new).entry(path.to_string()).or_default();
    if !list.iter().any(|x| x == guid) {
        list.push(guid.to_string());
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Note {
    pub guid: String,
    pub title: String,
    pub text: String,
    pub author: String,
    pub date: String,
    modified: String,
    /// who changed it last (`ModifiedAuthor`)
    modified_by: String,
    pub status: String,
    pub guids: Vec<String>,
    camera: Option<Value>,
    /// the place on a drawing
    pub spot: Option<Spot>,
    handles: Vec<String>,
    pub assigned: String,
    pub due: String,
    pub priority: String,
    pub labels: Vec<String>,
    pub comments: Vec<Comment>,
    /// pictures besides the one of the view, by the names of their files
    pub photos: Vec<String>,
    pub documents: Vec<Attached>,
    /// the other files of the topic, kept as they were (name, bytes): its viewpoints, pictures, documents
    other: Vec<(String, Vec<u8>)>,
    /// the markup as it was read: a topic from the file is written back as it was, comments, labels, references and
    /// all, only its status and who changed it are put in; a new note has none and is written by [markup]
    kept: Option<String>,
    /// the folder of the topic in the file
    dir: String,
    /// changed here: its kept markup gets the new status
    changed: bool,
}

/// The files of the BCF outside the topics (`project.bcfp`, extension schemas), kept as they were.
type Root = Vec<(String, Vec<u8>)>;

// ------------------------------------------------------------------------------------------ zip

fn crc(data: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(data);
    h.finalize()
}

pub(crate) fn zip_write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in files {
        // a photograph and a sound are packed already: to try again takes a second for each and wins nothing
        let packed = if parts::is_picture(name) || parts::is_sound(name) { data.clone() } else { miniz_oxide::deflate::compress_to_vec(data, 6) };
        let (method, body) = if packed.len() < data.len() { (8u16, packed) } else { (0u16, data.clone()) };
        let offset = out.len() as u32;
        let c = crc(data);
        le32(&mut out, 0x0403_4b50);
        le16(&mut out, 20);
        le16(&mut out, 0x0800);
        le16(&mut out, method);
        le16(&mut out, 0);
        le16(&mut out, 0x21);
        le32(&mut out, c);
        le32(&mut out, body.len() as u32);
        le32(&mut out, data.len() as u32);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&body);
        le32(&mut central, 0x0201_4b50);
        le16(&mut central, 20);
        le16(&mut central, 20);
        le16(&mut central, 0x0800);
        le16(&mut central, method);
        le16(&mut central, 0);
        le16(&mut central, 0x21);
        le32(&mut central, c);
        le32(&mut central, body.len() as u32);
        le32(&mut central, data.len() as u32);
        le16(&mut central, name.len() as u16);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, files.len() as u16);
    le16(&mut out, files.len() as u16);
    le32(&mut out, central.len() as u32);
    le32(&mut out, cd_offset);
    le16(&mut out, 0);
    out
}

fn zip_read(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    zip_read_some(b, |_| true)
}

/// The most that one file of an archive may become: a small archive that unpacks without end is no file to read.
const MOST: usize = 1 << 30;

/// The files of an archive whose name is `wanted`; the others are not unpacked.
pub(crate) fn zip_read_some(b: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16at = |i: usize| -> Result<usize, String> { b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize).ok_or_else(|| "truncated".to_string()) };
    let u32at = |i: usize| -> Result<usize, String> { b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize).ok_or_else(|| "truncated".to_string()) };
    let eocd = (0..b.len().saturating_sub(21)).rev().find(|&i| b[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06])).ok_or("not a zip (no end record)")?;
    let n = u16at(eocd + 10)?;
    let mut p = u32at(eocd + 16)?;
    let mut out = Vec::new();
    for _ in 0..n {
        if u32at(p)? != 0x0201_4b50 {
            return Err("damaged central directory".into());
        }
        let method = u16at(p + 10)?;
        let csize = u32at(p + 20)?;
        let (nl, xl, cl) = (u16at(p + 28)?, u16at(p + 30)?, u16at(p + 32)?);
        let local = u32at(p + 42)?;
        let name = String::from_utf8_lossy(b.get(p + 46..p + 46 + nl).ok_or("truncated name")?).into_owned();
        p += 46 + nl + xl + cl;
        if name.ends_with('/') || !wanted(&name) {
            continue;
        }
        let (lnl, lxl) = (u16at(local + 26)?, u16at(local + 28)?);
        let start = local + 30 + lnl + lxl;
        let raw = b.get(start..start + csize).ok_or("truncated data")?;
        let data = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MOST).map_err(|e| format!("inflate {name}: {e:?}"))?,
            m => return Err(format!("{name}: compression {m} is not read")),
        };
        out.push((name, data));
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ XML

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub(crate) fn unesc(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The text of the first `<tag>…</tag>` (or of `<tag attr…>…</tag>`).
pub(crate) fn inner(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let at = from + i;
        let after = &xml[at + open.len()..];
        let next = after.chars().next()?;
        if next == '>' || next.is_whitespace() || next == '/' {
            let gt = after.find('>')?;
            if after[..gt].ends_with('/') {
                return Some(String::new());
            }
            let body = &after[gt + 1..];
            let close = body.find(&format!("</{tag}>"))?;
            return Some(unesc(body[..close].trim()));
        }
        from = at + open.len();
    }
    None
}

/// The value of `attr` in the first `<tag …>`.
pub(crate) fn attr_of(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag} ");
    let i = xml.find(&open)?;
    let head = &xml[i..i + xml[i..].find('>')?];
    let key = format!("{attr}=\"");
    let j = head.find(&key)?;
    let rest = &head[j + key.len()..];
    Some(unesc(&rest[..rest.find('"')?]))
}

/// Every value of `attr` of the tags `tag`.
fn attrs_all(xml: &str, tag: &str, attr: &str) -> Vec<String> {
    let open = format!("<{tag} ");
    let key = format!("{attr}=\"");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let at = from + i;
        let end = at + xml[at..].find('>').unwrap_or(xml.len() - at);
        let head = &xml[at..end];
        if let Some(j) = head.find(&key) {
            let rest = &head[j + key.len()..];
            if let Some(q) = rest.find('"') {
                out.push(unesc(&rest[..q]));
            }
        }
        from = end;
    }
    out
}

pub(crate) fn xyz(xml: &str, tag: &str) -> Option<[f64; 3]> {
    let block = inner(xml, tag)?;
    Some([inner(&block, "X")?.parse().ok()?, inner(&block, "Y")?.parse().ok()?, inner(&block, "Z")?.parse().ok()?])
}

// ------------------------------------------------------------------------------------------ the file

fn bcf_path(model: &str) -> Result<String, ApiErr> {
    if model.is_empty() {
        return Err(err("bad_args", "notes are kept beside the model file: save the model first"));
    }
    let p = std::path::Path::new(model);
    let ending = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut to = p.with_extension("bcf");
    if matches!(ending.as_str(), "dxf" | "dwg") {
        // the first save of a drawing goes to a name of its own ("plan.edited.dxf"): its notes stay where they are
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(first) = unedited(&stem) {
            to = p.with_file_name(format!("{first}.bcf"));
        }
    }
    Ok(to.to_string_lossy().into_owned())
}

/// "plan" of "plan.edited" and "plan.edited-2".
fn unedited(stem: &str) -> Option<&str> {
    let (first, n) = stem.rsplit_once(".edited")?;
    let count = n.strip_prefix('-').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    (!first.is_empty() && (n.is_empty() || count)).then_some(first)
}

/// One topic from its files; `unit`: millimetres to a unit of the drawing, for a place that does not say it.
fn topic(dir: String, files: Vec<(String, Vec<u8>)>, unit: f64) -> Option<Note> {
    let (_, markup) = files.iter().find(|(n, _)| n == "markup.bcf")?;
    let x = String::from_utf8_lossy(markup).into_owned();
    let said = |tag: &str| parts::topic_text(&x, tag).unwrap_or_default();
    let mut n = Note {
        guid: attr_of(&x, "Topic", "Guid").unwrap_or(dir.clone()),
        title: said("Title"),
        text: said("Description"),
        author: said("CreationAuthor"),
        date: said("CreationDate"),
        modified: said("ModifiedDate"),
        modified_by: said("ModifiedAuthor"),
        status: match attr_of(&x, "Topic", "TopicStatus").unwrap_or_default().to_ascii_lowercase().as_str() {
            "closed" | "resolved" | "done" => "resolved".into(),
            _ => "open".into(),
        },
        assigned: said("AssignedTo"),
        due: said("DueDate"),
        priority: said("Priority"),
        labels: parts::labels(&x),
        comments: parts::comments(&x),
        photos: parts::photos(&x),
        documents: parts::documents(&x),
        ..Note::default()
    };
    let vp_name = inner(&x, "Viewpoint").unwrap_or_else(|| "viewpoint.bcfv".into());
    if let Some((_, vp)) = files.iter().find(|(f, _)| *f == vp_name) {
        let v = String::from_utf8_lossy(vp).into_owned();
        n.guids = attrs_all(&v, "Component", "IfcGuid");
        n.spot = parts::spot_of(&x, &v, unit);
        n.handles = parts::handles_of(&v);
        if let (None, Some(p), Some(d), Some(u)) = (&n.spot, xyz(&v, "CameraViewPoint"), xyz(&v, "CameraDirection"), xyz(&v, "CameraUpVector")) {
            let fov = inner(&v, "FieldOfView").and_then(|f| f.parse::<f64>().ok()).unwrap_or(60.0);
            n.camera = Some(json!({"position": p, "direction": d, "up": u, "fov": fov}));
        }
    }
    n.other = files.into_iter().filter(|(f, _)| f != "markup.bcf").collect();
    n.kept = Some(x);
    n.dir = dir;
    Some(n)
}

fn read(path: &str, unit: f64) -> Result<(Vec<Note>, Root), ApiErr> {
    let Ok(bytes) = std::fs::read(path) else { return Ok((Vec::new(), Vec::new())) };
    let files = zip_read(&bytes).map_err(|e| err("io", format!("{path}: {e}")))?;
    let newer = crate::bcf3::is_3(&files);
    let files = if newer { crate::bcf3::from_3(files) } else { files };
    let mut by_topic: Vec<(String, Vec<(String, Vec<u8>)>)> = Vec::new();
    let mut root = Vec::new();
    for (name, data) in files {
        if name.ends_with('/') {
            continue;
        }
        match name.split_once('/') {
            Some((dir, file)) => match by_topic.iter_mut().rfind(|t| t.0 == dir) {
                Some(t) => t.1.push((file.to_string(), data)),
                None => by_topic.push((dir.to_string(), vec![(file.to_string(), data)])),
            },
            // a file of BCF 3 stays one
            None if name != "bcf.version" || newer => root.push((name, data)),
            None => {}
        }
    }
    let mut out = Vec::new();
    for (dir, files) in by_topic {
        out.extend(topic(dir, files, unit));
    }
    // those of one second as they stand in the file: the numbers of the notes follow from this order
    out.sort_by(|a, b| a.date.cmp(&b.date));
    Ok((out, root))
}

/// The kept markup of a topic with its status and last change put in, the rest as it was.
fn patched(m: &str, n: &Note) -> String {
    let Some(at) = tag_at(m, "Topic") else { return m.to_string() };
    let Some(close) = m[at..].find("</Topic>").map(|i| at + i) else { return m.to_string() };
    let Some(head_end) = m[at..].find('>').map(|i| at + i) else { return m.to_string() };
    let status = if n.status == "resolved" { "Closed" } else { "Open" };
    let head = set_attr(&m[at..head_end], "TopicStatus", status);
    let mut body = m[head_end..close].to_string();
    for t in ["ModifiedDate", "ModifiedAuthor"] {
        if let (Some(a), Some(b)) = (body.find(&format!("<{t}>")), body.find(&format!("</{t}>"))) {
            let mut a = a;
            while a > 0 && matches!(body.as_bytes()[a - 1], b' ' | b'\t') {
                a -= 1;
            }
            let mut b = b + t.len() + 3;
            if body[b..].starts_with('\n') {
                b += 1;
            } else if body[b..].starts_with("\r\n") {
                b += 2;
            }
            body.replace_range(a..b, "");
        }
    }
    if !n.modified.is_empty() {
        let by = if n.modified_by.is_empty() { &n.author } else { &n.modified_by };
        let (Some(open), Some(p)) = (body.find("<CreationAuthor>"), body.find("</CreationAuthor>")) else { return m.to_string() };
        // on lines of their own, as indented as the author before them
        let line = body[..open].rfind('\n').map_or(0, |i| i + 1);
        let indent: String = body[line..open].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let add = format!("\n{indent}<ModifiedDate>{}</ModifiedDate>\n{indent}<ModifiedAuthor>{}</ModifiedAuthor>", esc(&n.modified), esc(by));
        body.insert_str(p + "</CreationAuthor>".len(), &add);
    }
    format!("{}{head}{body}{}", &m[..at], &m[close..])
}

/// Where the start tag `<tag …>` is (not `<tagMore`).
fn tag_at(xml: &str, tag: &str) -> Option<usize> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let at = from + i;
        match xml[at + open.len()..].chars().next() {
            Some(c) if c == '>' || c.is_whitespace() => return Some(at),
            _ => from = at + open.len(),
        }
    }
    None
}

/// A start tag (without its `>`) with `attr` set to `value`.
fn set_attr(head: &str, attr: &str, value: &str) -> String {
    for q in ['"', '\''] {
        let key = format!(" {attr}={q}");
        if let Some(j) = head.find(&key) {
            let from = j + key.len();
            if let Some(e) = head[from..].find(q) {
                return format!("{}{}{}", &head[..from], esc(value), &head[from + e..]);
            }
        }
    }
    format!("{head} {attr}=\"{}\"", esc(value))
}

/// The id of the viewpoint of a topic. BCF 2.1 wants a GUID there (markup.xsd, visinfo.xsd: the pattern of a UUID),
/// so it is the topic's own with its first eight digits turned over: the same note gets the same one each time.
fn vp_guid(topic: &str) -> String {
    topic
        .chars()
        .enumerate()
        .map(|(i, c)| if i < 8 { c.to_digit(16).and_then(|d| std::char::from_digit(15 - d, 16)).unwrap_or(c) } else { c })
        .collect()
}

fn markup(n: &Note, file: &str) -> String {
    let status = if n.status == "resolved" { "Closed" } else { "Open" };
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Markup>\n");
    if let Some(spot) = &n.spot {
        x += &parts::header(file, &n.date, spot);
    }
    x += &format!("  <Topic Guid=\"{}\" TopicType=\"Issue\" TopicStatus=\"{status}\">\n", esc(&n.guid));
    x += &format!("    <Title>{}</Title>\n", esc(&n.title));
    x += &format!("    <CreationDate>{}</CreationDate>\n", esc(&n.date));
    x += &format!("    <CreationAuthor>{}</CreationAuthor>\n", esc(&n.author));
    if !n.modified.is_empty() {
        x += &format!("    <ModifiedDate>{}</ModifiedDate>\n", esc(&n.modified));
        x += &format!("    <ModifiedAuthor>{}</ModifiedAuthor>\n", esc(if n.modified_by.is_empty() { &n.author } else { &n.modified_by }));
    }
    x += &format!("    <Description>{}</Description>\n", esc(&n.text));
    x += "  </Topic>\n";
    x += &format!("  <Viewpoints Guid=\"{}\">\n    <Viewpoint>viewpoint.bcfv</Viewpoint>\n", esc(&vp_guid(&n.guid)));
    if n.other.iter().any(|(f, _)| f == "snapshot.png") {
        x += "    <Snapshot>snapshot.png</Snapshot>\n";
    }
    x += "  </Viewpoints>\n</Markup>\n";
    x
}

fn viewpoint(n: &Note) -> String {
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<VisualizationInfo Guid=\"{}\">\n", esc(&vp_guid(&n.guid)));
    if !n.guids.is_empty() || !n.handles.is_empty() {
        x += "  <Components>\n    <Selection>\n";
        for g in &n.guids {
            x += &format!("      <Component IfcGuid=\"{}\"/>\n", esc(g));
        }
        for h in &n.handles {
            x += &format!("      <Component><OriginatingSystem>SikkatuCAD</OriginatingSystem><AuthoringToolId>{}</AuthoringToolId></Component>\n", esc(h));
        }
        x += "    </Selection>\n    <Visibility DefaultVisibility=\"true\"/>\n  </Components>\n";
    }
    if let Some(spot) = &n.spot {
        x += &parts::view_of(spot);
    } else if let Some(c) = &n.camera {
        let v3 = |k: &str| -> String {
            let a = &c[k];
            format!("<X>{}</X><Y>{}</Y><Z>{}</Z>", a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0))
        };
        x += "  <PerspectiveCamera>\n";
        x += &format!("    <CameraViewPoint>{}</CameraViewPoint>\n", v3("position"));
        x += &format!("    <CameraDirection>{}</CameraDirection>\n", v3("direction"));
        x += &format!("    <CameraUpVector>{}</CameraUpVector>\n", v3("up"));
        x += &format!("    <FieldOfView>{}</FieldOfView>\n", c["fov"].as_f64().unwrap_or(60.0));
        x += "  </PerspectiveCamera>\n";
    }
    x += "</VisualizationInfo>\n";
    x
}

fn write(path: &str, notes: &[Note], root: &Root) -> Result<(), ApiErr> {
    write_as(path, notes, root, crate::bcf3::is_3(root))
}

/// `newer`: as BCF 3.0.
fn write_as(path: &str, notes: &[Note], root: &Root, newer: bool) -> Result<(), ApiErr> {
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "bcf.version".into(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Version VersionId=\"2.1\"><DetailedVersion>2.1</DetailedVersion></Version>\n".to_vec(),
    )];
    // the lists of 3.0 mean nothing in 2.1
    files.extend(root.iter().filter(|f| f.0 != "bcf.version" && (newer || f.0 != "extensions.xml")).cloned());
    for n in notes {
        let dir = if n.dir.is_empty() { &n.guid } else { &n.dir };
        match &n.kept {
            Some(m) if n.changed => files.push((format!("{dir}/markup.bcf"), patched(m, n).into_bytes())),
            Some(m) => files.push((format!("{dir}/markup.bcf"), m.clone().into_bytes())),
            None => {
                files.push((format!("{dir}/markup.bcf"), markup(n, "").into_bytes()));
                files.push((format!("{dir}/viewpoint.bcfv"), viewpoint(n).into_bytes()));
            }
        }
        for (f, d) in &n.other {
            files.push((format!("{dir}/{f}"), d.clone()));
        }
    }
    let files = if newer { crate::bcf3::to_3(files) } else { files };
    // whole or not at all: the photographs of a day are in here
    let tmp = format!("{path}.partial");
    std::fs::write(&tmp, zip_write(&files)).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err("io", format!("write {path}: {e}"))
    })
}

fn uuid() -> String {
    let r = ifc::fresh_seed().unwrap_or(0x5eed_5eed_5eed_5eed_5eed_5eed_5eed_5eed);
    let mut b = r.to_le_bytes();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn note_json(n: &Note) -> Value {
    let size = |file: &str| n.file(file).map(<[u8]>::len);
    let mut out = json!({"guid": n.guid, "title": n.title, "text": n.text, "author": n.author, "date": n.date, "status": n.status,
           "guids": n.guids, "camera": n.camera, "snapshot": n.other.iter().any(|(f, _)| f == "snapshot.png")});
    if let Some(s) = &n.spot {
        let place = parts::spot_json(s);
        out["at"] = place["at"].clone();
        out["sheet"] = place["sheet"].clone();
        out["lines"] = place["lines"].clone();
        out["handles"] = json!(n.handles);
    }
    // only what is there: a note of before stays as it was
    for (key, value) in [("assigned", &n.assigned), ("due", &n.due), ("priority", &n.priority), ("modified", &n.modified), ("modified_by", &n.modified_by)] {
        if !value.is_empty() {
            out[key] = json!(value);
        }
    }
    if !n.labels.is_empty() {
        out["labels"] = json!(n.labels);
    }
    if !n.comments.is_empty() {
        out["comments"] = json!(n.comments.iter().map(|c| json!({"author": c.author, "date": c.date, "text": c.text})).collect::<Vec<_>>());
    }
    if !n.photos.is_empty() {
        out["photos"] = json!(n.photos.iter().map(|f| json!({"file": f, "bytes": size(f)})).collect::<Vec<_>>());
    }
    let (sounds, papers): (Vec<&Attached>, Vec<&Attached>) = n.documents.iter().partition(|d| parts::is_sound(&d.file));
    for (key, list) in [("voice", sounds), ("documents", papers)] {
        if !list.is_empty() {
            out[key] = json!(list.iter().map(|d| json!({"file": d.file, "said": d.said, "bytes": size(&d.file)})).collect::<Vec<_>>());
        }
    }
    out
}

impl Note {
    /// When it was changed last; empty: never.
    pub fn modified_day(&self) -> &str {
        &self.modified
    }

    /// A file of the topic.
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.other.iter().find(|(f, _)| f == name).map(|(_, d)| d.as_slice())
    }

    /// The picture of the view that the note was written in.
    pub fn view_picture(&self) -> Option<String> {
        self.kept.as_deref().and_then(parts::view_picture)
    }

    /// The first of `photo-1.jpg`, `photo-2.jpg` ... that the topic does not have.
    fn free_name(&self, what: &str, ending: &str) -> String {
        (1..).map(|i| format!("{what}-{i}")).find(|s| !self.other.iter().any(|(f, _)| f.rsplit_once('.').is_some_and(|(a, _)| a == s))).map(|s| format!("{s}.{ending}")).expect("numbers do not end")
    }
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// What the notes are kept beside, and what they need of the session.
pub struct Desk<'a> {
    /// The file of the model or of the drawing, as its session has it.
    pub path: &'a str,
    /// The file that the notes are beside: that one, unless the app read it from a copy.
    pub beside: &'a str,
    /// Millimetres to a unit of a drawing; `None`: a model.
    pub unit: Option<f64>,
    /// Draws the view of a camera as PNG (`add_note {snapshot: true}`), when the session can.
    pub shoot: &'a dyn Fn(&Value) -> Option<Vec<u8>>,
    /// Reads a file that a request names.
    pub fetch: &'a dyn Fn(&str) -> Result<Vec<u8>, ApiErr>,
    /// Where a file goes that a request asks for.
    pub target: &'a dyn Fn(&Value) -> Result<String, ApiErr>,
}

/// The beginning of a text as a title: its first line, cut between two words.
fn beginning(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or("");
    let Some((end, _)) = line.char_indices().nth(60) else { return line.to_string() };
    let cut = line[..end].rfind(char::is_whitespace).filter(|i| *i >= end / 2).unwrap_or(end);
    format!("{}…", line[..cut].trim_end_matches(|c: char| c.is_whitespace() || c == ','))
}

/// The camera above a place of a drawing: five metres of the house around it, or all that is drawn there.
fn from_above(s: &Spot) -> Value {
    let far = s.lines.iter().flat_map(|l| [(l[0], l[1]), (l[2], l[3])]).map(|(x, y)| (x - s.at[0]).abs().max((y - s.at[1]).abs())).fold(2500.0 / s.unit, f64::max);
    json!({"eye": [s.at[0], s.at[1], far * 2.0], "target": [s.at[0], s.at[1], 0.0], "fov": 60.0})
}

/// The most that one photograph or recording may have.
const MOST_BYTES: usize = 60 << 20;

/// A day (`2026-12-30`) or a moment as BCF writes it.
fn moment(s: &str) -> Result<String, ApiErr> {
    let digits = |r: std::ops::Range<usize>| s.get(r).and_then(|d| d.parse::<u32>().ok());
    let day = s.len() >= 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' && digits(0..4).is_some() && digits(5..7).is_some_and(|m| (1..=12).contains(&m)) && digits(8..10).is_some_and(|d| (1..=31).contains(&d));
    match (day, s.len()) {
        (true, 10) => Ok(format!("{s}T00:00:00Z")),
        (true, _) if s.as_bytes()[10] == b'T' => Ok(s.to_string()),
        _ => Err(crate::refusal::Refusal::bad("bad_date", format!("\"due\" is a day, 2026-12-30, not {s}")).param("due").into()),
    }
}

/// Puts what a request says into a note that has its markup: words, people, days, an answer, photographs, a recording, the
/// place. What it does not name stays.
fn change(n: &mut Note, v: &Value, desk: &Desk, author: &str, now: &str) -> Result<(), ApiErr> {
    let mut m = n.kept.clone().unwrap_or_default();
    let word = |key: &str| v.get(key).filter(|x| !x.is_null()).map(|x| x.as_str().unwrap_or_default().trim().to_string());
    for (key, tag) in [("title", "Title"), ("text", "Description"), ("assigned", "AssignedTo"), ("priority", "Priority")] {
        if let Some(s) = word(key) {
            if key == "title" && s.is_empty() {
                continue; // a topic has a title
            }
            m = parts::topic_set(&m, tag, &s);
        }
    }
    if let Some(d) = word("due") {
        m = parts::topic_set(&m, "DueDate", &if d.is_empty() { d } else { moment(&d)? });
    }
    if v.get("labels").is_some_and(Value::is_array) {
        m = parts::labelled(&m, &strings(v, "labels"));
    }
    if let Some(text) = word("comment").filter(|s| !s.is_empty()) {
        m = parts::add_comment(&m, &uuid(), &Comment { author: author.into(), date: now.into(), text });
    }
    for file in strings(v, "remove") {
        if !n.photos.contains(&file) && !n.documents.iter().any(|d| d.file == file) {
            return Err(err("not_found", format!("the note has no file {file}")));
        }
        m = parts::drop_file(&m, &file);
        n.other.retain(|(f, _)| *f != file);
    }
    let fetched = |name: &str| -> Result<Vec<u8>, ApiErr> {
        let bytes = (desk.fetch)(name)?;
        if bytes.len() > MOST_BYTES {
            return Err(crate::refusal::Refusal::bad("too_large", format!("{name} has {} MB, the most is {}", bytes.len() >> 20, MOST_BYTES >> 20)).into());
        }
        Ok(bytes)
    };
    for name in strings(v, "photos") {
        let bytes = fetched(&name)?;
        let ending = match &bytes[..] {
            [0xFF, 0xD8, 0xFF, ..] => "jpg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            _ => return Err(crate::refusal::Refusal::bad("not_a_picture", format!("{name} is no JPEG and no PNG")).param("photos").into()),
        };
        let file = n.free_name("photo", ending);
        m = parts::add_photo(&m, &uuid(), &file);
        n.other.push((file, bytes));
    }
    if let Some(name) = word("voice").filter(|s| !s.is_empty()) {
        if !parts::is_sound(&name) {
            return Err(crate::refusal::Refusal::bad("not_a_sound", format!("{name} is no recording (m4a, mp3, ogg, wav, 3gp)")).param("voice").into());
        }
        let bytes = fetched(&name)?;
        let file = n.free_name("voice", &parts::ending(&name));
        let said = v.get("seconds").and_then(Value::as_f64).filter(|s| *s >= 0.0 && *s < 360_000.0).map(|s| s.round() as u64).map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_default();
        m = parts::add_document(&m, &uuid(), &Attached { file: file.clone(), said });
        n.other.push((file, bytes));
    }
    if let (Some(unit), true) = (desk.unit, v.get("at").is_some_and(|a| !a.is_null()) && n.spot.is_some()) {
        // moved: what is drawn around the place goes with it, unless there is something else to draw
        let old = n.spot.clone().expect("looked");
        let mut new = parts::spot_asked(v, unit)?.expect("it has a place");
        if v.get("shapes").is_none() {
            let by = [new.at[0] - old.at[0], new.at[1] - old.at[1]];
            new.lines = old.lines.iter().map(|l| [l[0] + by[0], l[1] + by[1], l[2] + by[0], l[3] + by[1]]).collect();
        }
        n.spot = Some(new);
        let file = inner(&m, "Filename").unwrap_or_default();
        if let (Some(a), Some(b)) = (m.find("  <Header>"), m.find("</Header>\n")) {
            m = format!("{}{}{}", &m[..a], parts::header(&file, now, n.spot.as_ref().expect("set")), &m[b + "</Header>\n".len()..]);
        }
        let name = inner(&m, "Viewpoint").unwrap_or_else(|| "viewpoint.bcfv".into());
        let view = viewpoint(n).into_bytes();
        n.other.retain(|(f, _)| *f != name);
        n.other.push((name, view));
    }
    n.kept = Some(m);
    Ok(())
}

/// What a note looks like once its files have changed.
fn again(n: Note, unit: f64) -> Note {
    let (status, modified, modified_by, changed) = (n.status.clone(), n.modified.clone(), n.modified_by.clone(), n.changed);
    let markup = n.kept.clone().unwrap_or_default().into_bytes();
    let files = std::iter::once(("markup.bcf".to_string(), markup)).chain(n.other).collect();
    let new = topic(n.dir, files, unit).expect("it has a markup");
    Note { status, modified, modified_by, changed, ..new }
}

impl Desk<'_> {
    /// A model and a drawing of one name share a file: each lists its own.
    fn has(&self, n: &Note) -> bool {
        if self.unit.is_some() { n.spot.is_some() || (n.camera.is_none() && n.guids.is_empty()) } else { n.spot.is_none() }
    }
}

/// The notes of a drawing with the number that each has on it.
pub(crate) fn of_drawing(path: &str, unit: f64) -> Result<Vec<(usize, Note)>, ApiErr> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let (notes, _) = read(&bcf_path(path)?, unit)?;
    Ok(notes.into_iter().filter(|n| n.spot.is_some() || (n.camera.is_none() && n.guids.is_empty())).enumerate().map(|(i, n)| (i + 1, n)).collect())
}

/// The status that a request gives a note.
fn status_asked(v: &Value) -> Result<Option<&str>, ApiErr> {
    match v.get("status").and_then(|x| x.as_str()) {
        Some(s) if !["open", "resolved"].contains(&s) => Err(crate::refusal::Refusal::bad("no_such_value", format!("\"status\" is open or resolved, not {s}")).param("status").into()),
        s => Ok(s),
    }
}

/// An answer to a check of an element: a note with a label that says which.
pub(crate) struct Answer {
    /// The number of the note in the list of the model.
    pub n: usize,
    pub note: Note,
    pub what: String,
    pub stamp: String,
}

/// The answers beside a model to the checks of its elements, in the order that they were given.
pub(crate) fn answers(model: &str) -> Result<Vec<Answer>, ApiErr> {
    if model.is_empty() {
        return Ok(Vec::new());
    }
    let (notes, _) = read(&bcf_path(model)?, 1.0)?;
    Ok(notes.into_iter().filter(|n| n.spot.is_none()).enumerate().filter_map(|(i, note)| {
        let (what, stamp) = note.labels.iter().find_map(|l| l.strip_prefix(crate::site::LABEL)?.split_once(':')).map(|(a, b)| (a.to_string(), b.to_string()))?;
        Some(Answer { n: i + 1, note, what, stamp })
    }).collect())
}

/// `notes`, `add_note`, `edit_note`, `resolve_note`, `delete_note` and `note_file` of the model or drawing on the desk.
pub fn op(desk: &Desk, op: &str, v: &Value) -> Result<Value, ApiErr> {
    let path = bcf_path(desk.beside)?;
    let unit = desk.unit.unwrap_or(1.0);
    let stamp = |path: &str| std::fs::metadata(path).ok().map(|m| format!("{}-{:?}", m.len(), m.modified().ok()));
    if op == "notes" {
        // for a screen that asks whether somebody has written one since
        let now = json!(stamp(&path).unwrap_or_default());
        if v.get("stamp") == Some(&now) {
            return Ok(json!({"same": true, "stamp": now}));
        }
    }
    let (mut notes, root) = read(&path, unit)?;
    let by = v.get("author").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).unwrap_or("SikkatuCAD").to_string();
    let now = crate::edit::now_iso();
    let find = |notes: &[Note]| -> Result<usize, ApiErr> {
        let g = v.get("guid").and_then(|x| x.as_str()).ok_or_else(|| err("bad_args", format!("{op} needs \"guid\"")))?;
        notes.iter().position(|n| n.guid == g).ok_or_else(|| err("not_found", format!("no note {g}")))
    };
    match op {
        "notes" => {
            let want = v.get("status").and_then(|x| x.as_str());
            let numbered = notes.iter().filter(|n| desk.has(n)).enumerate().filter(|(_, n)| want.is_none_or(|w| n.status == w));
            let list: Vec<Value> = numbered
                .map(|(i, n)| {
                    let mut j = note_json(n);
                    j["n"] = json!(i + 1);
                    j
                })
                .collect();
            Ok(json!({"notes": list, "total": list.len(), "file": path, "stamp": stamp(&path).unwrap_or_default()}))
        }
        "add_note" => {
            let has = |key: &str| v.get(key).is_some_and(|x| x.as_array().map_or(x.is_string(), |a| !a.is_empty()));
            let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
            let titled = v.get("title").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty());
            if text.trim().is_empty() && !has("photos") && !has("voice") {
                return Err(err("bad_args", "add_note needs \"text\", or a photograph or a recording that says it"));
            }
            let mut n = Note {
                guid: uuid(),
                title: titled.map_or_else(|| beginning(text), str::to_string),
                text: text.to_string(),
                author: by.clone(),
                date: now.clone(),
                status: "open".into(),
                guids: strings(v, "guids"),
                camera: v.get("camera").filter(|c| c.is_object()).cloned(),
                handles: strings(v, "handles"),
                ..Note::default()
            };
            if n.title.is_empty() {
                n.title = format!("{} {}", n.date.get(..10).unwrap_or(""), n.date.get(11..16).unwrap_or("")); // a photograph without words
            }
            if let Some(unit) = desk.unit {
                n.spot = parts::spot_asked(v, unit)?;
            }
            // a picture of the note's view: the camera of the note, or the model seen whole
            if v.get("snapshot").and_then(|x| x.as_bool()) == Some(true) {
                let cam = n.camera.as_ref().map(|c| {
                    let (p, d) = (&c["position"], &c["direction"]);
                    let f = |a: &Value, i: usize| a[i].as_f64().unwrap_or(0.0);
                    json!({"eye": [f(p, 0), f(p, 1), f(p, 2)], "target": [f(p, 0) + 10.0 * f(d, 0), f(p, 1) + 10.0 * f(d, 1), f(p, 2) + 10.0 * f(d, 2)]})
                });
                let cam = n.spot.as_ref().map_or(cam, |s| Some(from_above(s)));
                match (desk.shoot)(&json!({"camera": cam, "highlight": n.guids, "size": [1024, 768]})) {
                    Some(png) => n.other.push(("snapshot.png".into(), png)),
                    None => return Err(err("not_supported_for_format", "this session draws no picture for the note")),
                }
            }
            let file = std::path::Path::new(desk.beside).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            n.dir = n.guid.clone();
            n.kept = Some(markup(&n, &file));
            n.other.insert(0, ("viewpoint.bcfv".into(), viewpoint(&n).into_bytes()));
            let more: serde_json::Map<String, Value> = v.as_object().into_iter().flatten().filter(|(k, _)| matches!(k.as_str(), "assigned" | "due" | "priority" | "labels" | "photos" | "voice" | "seconds")).map(|(k, x)| (k.clone(), x.clone())).collect();
            change(&mut n, &Value::Object(more), desk, &by, &now)?;
            let mut n = again(n, unit);
            // what was looked at and is right is closed from the beginning
            if status_asked(v)? == Some("resolved") {
                n.status = "resolved".into();
                n.changed = true;
            }
            let mut out = note_json(&n);
            notes.push(n);
            write(&path, &notes, &root)?;
            out["n"] = json!(notes.iter().filter(|n| desk.has(n)).count());
            Ok(json!({"note": out, "total": notes.len(), "file": path, "stamp": stamp(&path).unwrap_or_default()}))
        }
        "edit_note" => {
            let i = find(&notes)?;
            let mut n = notes[i].clone();
            change(&mut n, v, desk, &by, &now)?;
            if let Some(s) = status_asked(v)? {
                if s == "resolved" && n.status != s {
                    closed_add(desk.path, &n.guid);
                }
                n.status = s.into();
            }
            n.modified = now;
            n.modified_by = by;
            n.changed = true;
            notes[i] = again(n, unit);
            write(&path, &notes, &root)?;
            Ok(json!({"note": note_json(&notes[i]), "total": notes.len(), "file": path, "stamp": stamp(&path).unwrap_or_default()}))
        }
        "notes_copy" => {
            let newer = match v.get("version").and_then(|x| x.as_str()) {
                None | Some("2.1") => false,
                Some("3.0") => true,
                Some(other) => return Err(crate::refusal::Refusal::bad("no_such_value", format!("\"version\" is 2.1 or 3.0, not {other}")).param("version").into()),
            };
            let to = (desk.target)(v)?;
            write_as(&to, &notes, &root, newer)?;
            Ok(json!({"path": to, "total": notes.len(), "version": if newer { "3.0" } else { "2.1" }}))
        }
        "note_file" => {
            let n = &notes[find(&notes)?];
            let name = v.get("name").and_then(|x| x.as_str()).unwrap_or_default();
            let bytes = n.file(name).ok_or_else(|| err("not_found", format!("the note has no file {name}")))?;
            let to = (desk.target)(v)?;
            std::fs::write(&to, bytes).map_err(|e| err("io", format!("write {to}: {e}")))?;
            Ok(json!({"name": name, "bytes": bytes.len(), "path": to}))
        }
        "resolve_note" | "delete_note" => {
            let i = find(&notes)?;
            let g = notes[i].guid.clone();
            if op == "delete_note" {
                notes.remove(i);
            } else {
                notes[i].status = "resolved".into();
                notes[i].modified = now;
                notes[i].modified_by = by;
                notes[i].changed = true;
                closed_add(desk.path, &g);
            }
            write(&path, &notes, &root)?;
            Ok(json!({"guid": g, "done": op, "total": notes.len()}))
        }
        _ => Err(err("bad_args", format!("unknown op {op}"))),
    }
}

/// One thing to note of a check: what it is called, what it says, the elements and the place.
struct Found {
    title: String,
    text: String,
    guids: Vec<String>,
    at: Value,
}

/// What a reply of a check has to note. Of `clash` one straight run is one note with all that it runs into, of `ids_check`
/// all elements that fail for one reason are one.
fn found(reply: &Value, check: &str) -> Vec<Found> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    match check {
        "clash" => list(&reply["groups"])
            .iter()
            .map(|g| {
                let hits: Vec<&Value> = list(&g["findings"]).iter().filter_map(|i| reply["findings"].get(i.as_u64()? as usize)).collect();
                let mut guids: Vec<String> = Vec::new();
                for x in hits.iter().flat_map(|f| strings(f, "guids")) {
                    if !guids.contains(&x) {
                        guids.push(x);
                    }
                }
                let mut text: Vec<String> = hits.iter().map(|f| word(&f["msg"])).collect();
                text.extend(crate::ifc_doc::ifc_clash::way_out(g));
                let first = hits.first().copied().unwrap_or(&Value::Null);
                Found { title: format!("clash: {}", first["kind"].as_str().unwrap_or("structure")), text: text.join("\n"), guids, at: first["at"].clone() }
            })
            .collect(),
        "ids_check" => list(&reply["specs"])
            .iter()
            .flat_map(|s| {
                let of = |items: &Value| list(items).iter().filter_map(|i| i["guid"].as_str().map(str::to_string)).collect::<Vec<_>>();
                let title = format!("ids_check: {}", s["name"].as_str().unwrap_or(""));
                let mut out: Vec<Found> = Vec::new();
                for (r, g) in list(&s["requirements"]).iter().flat_map(|r| list(&r["groups"]).into_iter().map(move |g| (r.clone(), g))) {
                    let more = [word(&r["instructions"]), word(&s["instructions"])].into_iter().find(|t| !t.is_empty());
                    out.push(Found { title: title.clone(), text: [Some(word(&g["msg"])), more].into_iter().flatten().collect::<Vec<_>>().join("\n"), guids: of(&g["items"]), at: Value::Null });
                }
                if !of(&s["unwanted"]).is_empty() {
                    out.push(Found { title, text: "these elements must not be in the model".into(), guids: of(&s["unwanted"]), at: Value::Null });
                }
                out
            })
            .collect(),
        _ => list(&reply["findings"])
            .iter()
            .map(|f| {
                let mut guids = strings(f, "guids");
                guids.extend(f["element"].as_str().map(str::to_string));
                Found { title: format!("{check}: {}", f["code"].as_str().unwrap_or(check)), text: word(&f["msg"]), guids, at: f["at"].clone() }
            })
            .collect(),
    }
}

/// What has been noted about each finding of `clash`: `note: {guid, status}` where a note names both of its elements. A
/// finding whose note is resolved was looked at and is meant to be so.
pub fn mark(model: &str, reply: &mut Value) {
    let Ok((notes, _)) = bcf_path(model).and_then(|p| read(&p, 1.0)) else { return };
    for f in reply["findings"].as_array_mut().into_iter().flatten() {
        let guids = strings(f, "guids");
        // the last word counts
        if let Some(n) = notes.iter().rev().find(|n| !guids.is_empty() && guids.iter().all(|g| n.guids.contains(g))) {
            f["note"] = json!({"guid": n.guid, "status": n.status});
        }
    }
}

/// `as_notes`: each finding of a check becomes a note looking at it; one that is noted already is left as it is.
pub fn from_findings(model: &str, reply: &Value, check: &str) -> Result<usize, ApiErr> {
    let path = bcf_path(model)?;
    let (mut notes, root) = read(&path, 1.0)?;
    let mut added = 0;
    for f in found(reply, check) {
        let same = |n: &Note| n.guids.len() == f.guids.len() && f.guids.iter().all(|g| n.guids.contains(g));
        if check != "model_check" && check != "mep_check" && notes.iter().any(same) {
            continue;
        }
        let camera = f.at.as_array().filter(|a| a.len() == 3).map(|a| {
            let p = [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)];
            let d = [-0.5774, 0.5774, -0.5774];
            json!({"position": [p[0] + 5.0, p[1] - 5.0, p[2] + 5.0], "direction": d, "up": [-0.4082, 0.4082, 0.8165], "fov": 60.0})
        });
        notes.push(Note {
            guid: uuid(),
            title: f.title,
            text: f.text,
            author: "SikkatuCAD".into(),
            date: crate::edit::now_iso(),
            status: "open".into(),
            guids: f.guids,
            camera,
            ..Note::default()
        });
        added += 1;
    }
    if added > 0 {
        write(&path, &notes, &root)?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_model(path: &str, name: &str, v: &Value) -> Result<Value, ApiErr> {
        let desk = Desk { path, beside: path, unit: None, shoot: &|_| None, fetch: &|f| Ok(std::fs::read(f).unwrap()), target: &|v| Ok(v["path"].as_str().unwrap().into()) };
        op(&desk, name, v)
    }

    #[test]
    fn a_topic_of_another_program_comes_back_as_it_was() {
        let dir = std::env::temp_dir().join(format!("cb-notes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("m.ifc").to_string_lossy().into_owned();
        let t = "0f1e2d3c-4b5a-4968-8776-655443322110";
        let markup = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Markup>\n  <Topic Guid=\"{t}\" TopicType=\"Issue\" TopicStatus=\"Active\">\n    <Title>Duct</Title>\n    <Labels>MEP</Labels>\n    <CreationDate>2026-01-02T03:04:05Z</CreationDate>\n    <CreationAuthor>a@b.c</CreationAuthor>\n    <ModifiedDate>2026-01-03T00:00:00Z</ModifiedDate>\n    <ModifiedAuthor>a@b.c</ModifiedAuthor>\n    <AssignedTo>c@d.e</AssignedTo>\n  </Topic>\n  <Comment Guid=\"1f1e2d3c-4b5a-4968-8776-655443322110\">\n    <Date>2026-01-02T03:05:00Z</Date>\n    <Author>c@d.e</Author>\n    <Comment>Moved it</Comment>\n    <ModifiedDate>2026-01-02T04:00:00Z</ModifiedDate>\n  </Comment>\n  <Viewpoints Guid=\"2f1e2d3c-4b5a-4968-8776-655443322110\">\n    <Viewpoint>vp1.bcfv</Viewpoint>\n  </Viewpoints>\n</Markup>\n"
        );
        let vp = b"<VisualizationInfo Guid=\"2f1e2d3c-4b5a-4968-8776-655443322110\"><Components><Visibility DefaultVisibility=\"false\"/></Components></VisualizationInfo>".to_vec();
        let files = vec![
            ("bcf.version".to_string(), b"<Version VersionId=\"2.1\"/>".to_vec()),
            ("project.bcfp".to_string(), b"<ProjectExtension/>".to_vec()),
            (format!("{t}/markup.bcf"), markup.clone().into_bytes()),
            (format!("{t}/vp1.bcfv"), vp.clone()),
        ];
        let bcf = dir.join("m.bcf");
        std::fs::write(&bcf, zip_write(&files)).unwrap();
        let read_back = |name: &str| -> Option<Vec<u8>> {
            zip_read(&std::fs::read(&bcf).unwrap()).unwrap().into_iter().find(|(n, _)| n == name).map(|(_, d)| d)
        };
        // a new note leaves the other topic untouched, byte for byte
        let added = on_model(&model, "add_note", &json!({"text": "ours"})).unwrap();
        assert_eq!(read_back(&format!("{t}/markup.bcf")).unwrap(), markup.as_bytes());
        assert_eq!(read_back(&format!("{t}/vp1.bcfv")).unwrap(), vp);
        assert_eq!(read_back("project.bcfp").unwrap(), b"<ProjectExtension/>");
        let ours = added["note"]["guid"].as_str().unwrap().to_string();
        let vx = String::from_utf8(read_back(&format!("{ours}/viewpoint.bcfv")).unwrap()).unwrap();
        let vg = attr_of(&vx, "VisualizationInfo", "Guid").unwrap();
        assert_ne!(vg, ours);
        assert!(vg.len() == 36 && vg.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() }), "{vg}");
        // resolving it changes its status and last change only
        on_model(&model, "resolve_note", &json!({"guid": t, "author": "me"})).unwrap();
        let m = String::from_utf8(read_back(&format!("{t}/markup.bcf")).unwrap()).unwrap();
        assert!(m.contains("TopicStatus=\"Closed\""), "{m}");
        assert!(m.contains("    <CreationAuthor>a@b.c</CreationAuthor>\n    <ModifiedDate>"), "{m}");
        assert!(m.contains("</ModifiedDate>\n    <ModifiedAuthor>me</ModifiedAuthor>\n    <AssignedTo>"), "{m}");
        assert_eq!(m.matches("<ModifiedDate>").count(), 2, "the topic's and the comment's: {m}");
        assert!(m.contains("<Labels>MEP</Labels>") && m.contains("<AssignedTo>c@d.e</AssignedTo>") && m.contains("<Comment>Moved it</Comment>"));
        assert!(m.contains("<Viewpoint>vp1.bcfv</Viewpoint>"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zip_reads_back() {
        let files = vec![("a/b.txt".to_string(), b"hello hello hello hello".to_vec()), ("c".to_string(), vec![1, 2, 3])];
        let back = zip_read(&zip_write(&files)).unwrap();
        assert_eq!(back, files);
    }

    #[test]
    fn markup_and_viewpoint_read_back() {
        let n = Note { guid: "g1".into(), title: "T <1>".into(), text: "a & b".into(), status: "resolved".into(), guids: vec!["0abc".into()],
                       camera: Some(json!({"position": [1.0, 2.0, 3.0], "direction": [0.0, 1.0, 0.0], "up": [0.0, 0.0, 1.0], "fov": 50.0})), ..Note::default() };
        let m = markup(&n, "");
        let v = viewpoint(&n);
        assert_eq!(inner(&m, "Title").unwrap(), "T <1>");
        assert_eq!(inner(&m, "Description").unwrap(), "a & b");
        assert_eq!(attr_of(&m, "Topic", "TopicStatus").unwrap(), "Closed");
        assert_eq!(attrs_all(&v, "Component", "IfcGuid"), vec!["0abc".to_string()]);
        assert_eq!(xyz(&v, "CameraViewPoint").unwrap(), [1.0, 2.0, 3.0]);
    }
}
