// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C19: notes on a model, kept beside it in BCF 2.1 (`NAME.bcf`, a zip), so that a BIM program reads them and its
//! own come back. A note (a BCF topic) has a title, a text, an author, a time, a status (`open` or `resolved`), the
//! GlobalIds of its elements and a camera (`position`, `direction`, `up`, `fov`).
//!
//!  - `notes {status?}`: the notes of the model;
//!  - `add_note {text, title?, author?, guids?, camera?}`, `resolve_note {guid}`, `delete_note {guid}`;
//!  - `model_check` and `mep_check` with `as_notes: true` turn their findings into notes;
//!  - the passport of a save (`*.json`) names the notes resolved in this session (`notes_closed`).
//!
//! The file is read and written whole on each change; topics of other programs are kept as they are, only the
//! fields named above are read.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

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
struct Note {
    guid: String,
    title: String,
    text: String,
    author: String,
    date: String,
    modified: String,
    /// who changed it last (`ModifiedAuthor`)
    modified_by: String,
    status: String,
    guids: Vec<String>,
    camera: Option<Value>,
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

fn zip_write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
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
        let (lnl, lxl) = (u16at(local + 26)?, u16at(local + 28)?);
        let start = local + 30 + lnl + lxl;
        let raw = b.get(start..start + csize).ok_or("truncated data")?;
        let data = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(raw).map_err(|e| format!("inflate {name}: {e:?}"))?,
            m => return Err(format!("{name}: compression {m} is not read")),
        };
        if !name.ends_with('/') {
            out.push((name, data));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ XML

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unesc(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The text of the first `<tag>…</tag>` (or of `<tag attr…>…</tag>`).
fn inner(xml: &str, tag: &str) -> Option<String> {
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
fn attr_of(xml: &str, tag: &str, attr: &str) -> Option<String> {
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

fn xyz(xml: &str, tag: &str) -> Option<[f64; 3]> {
    let block = inner(xml, tag)?;
    Some([inner(&block, "X")?.parse().ok()?, inner(&block, "Y")?.parse().ok()?, inner(&block, "Z")?.parse().ok()?])
}

// ------------------------------------------------------------------------------------------ the file

fn bcf_path(model: &str) -> Result<String, ApiErr> {
    if model.is_empty() {
        return Err(err("bad_args", "notes are kept beside the model file: save the model first"));
    }
    Ok(std::path::Path::new(model).with_extension("bcf").to_string_lossy().into_owned())
}

fn read(path: &str) -> Result<(Vec<Note>, Root), ApiErr> {
    let Ok(bytes) = std::fs::read(path) else { return Ok((Vec::new(), Vec::new())) };
    let files = zip_read(&bytes).map_err(|e| err("io", format!("{path}: {e}")))?;
    let mut by_topic: HashMap<String, Vec<(String, Vec<u8>)>> = HashMap::new();
    let mut root = Vec::new();
    for (name, data) in files {
        if name.ends_with('/') {
            continue;
        }
        match name.split_once('/') {
            Some((dir, file)) => by_topic.entry(dir.to_string()).or_default().push((file.to_string(), data)),
            None if name != "bcf.version" => root.push((name, data)),
            None => {}
        }
    }
    let mut out = Vec::new();
    for (dir, files) in by_topic {
        let Some((_, markup)) = files.iter().find(|(n, _)| n == "markup.bcf") else { continue };
        let x = String::from_utf8_lossy(markup).into_owned();
        let mut n = Note {
            guid: attr_of(&x, "Topic", "Guid").unwrap_or(dir.clone()),
            title: inner(&x, "Title").unwrap_or_default(),
            text: inner(&x, "Description").unwrap_or_default(),
            author: inner(&x, "CreationAuthor").unwrap_or_default(),
            date: inner(&x, "CreationDate").unwrap_or_default(),
            modified: inner(&x, "ModifiedDate").unwrap_or_default(),
            modified_by: inner(&x, "ModifiedAuthor").unwrap_or_default(),
            status: match attr_of(&x, "Topic", "TopicStatus").unwrap_or_default().to_ascii_lowercase().as_str() {
                "closed" | "resolved" | "done" => "resolved".into(),
                _ => "open".into(),
            },
            ..Note::default()
        };
        let vp_name = inner(&x, "Viewpoint").unwrap_or_else(|| "viewpoint.bcfv".into());
        if let Some((_, vp)) = files.iter().find(|(f, _)| *f == vp_name) {
            let v = String::from_utf8_lossy(vp).into_owned();
            n.guids = attrs_all(&v, "Component", "IfcGuid");
            if let (Some(p), Some(d), Some(u)) = (xyz(&v, "CameraViewPoint"), xyz(&v, "CameraDirection"), xyz(&v, "CameraUpVector")) {
                let fov = inner(&v, "FieldOfView").and_then(|f| f.parse::<f64>().ok()).unwrap_or(60.0);
                n.camera = Some(json!({"position": p, "direction": d, "up": u, "fov": fov}));
            }
        }
        n.other = files.into_iter().filter(|(f, _)| f != "markup.bcf").collect();
        n.kept = Some(x);
        n.dir = dir;
        out.push(n);
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.guid.cmp(&b.guid)));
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

fn markup(n: &Note) -> String {
    let status = if n.status == "resolved" { "Closed" } else { "Open" };
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Markup>\n");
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
    if !n.guids.is_empty() {
        x += "  <Components>\n    <Selection>\n";
        for g in &n.guids {
            x += &format!("      <Component IfcGuid=\"{}\"/>\n", esc(g));
        }
        x += "    </Selection>\n    <Visibility DefaultVisibility=\"true\"/>\n  </Components>\n";
    }
    if let Some(c) = &n.camera {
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
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "bcf.version".into(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Version VersionId=\"2.1\"><DetailedVersion>2.1</DetailedVersion></Version>\n".to_vec(),
    )];
    files.extend(root.iter().cloned());
    for n in notes {
        let dir = if n.dir.is_empty() { &n.guid } else { &n.dir };
        match &n.kept {
            Some(m) if n.changed => files.push((format!("{dir}/markup.bcf"), patched(m, n).into_bytes())),
            Some(m) => files.push((format!("{dir}/markup.bcf"), m.clone().into_bytes())),
            None => {
                files.push((format!("{dir}/markup.bcf"), markup(n).into_bytes()));
                files.push((format!("{dir}/viewpoint.bcfv"), viewpoint(n).into_bytes()));
            }
        }
        for (f, d) in &n.other {
            files.push((format!("{dir}/{f}"), d.clone()));
        }
    }
    std::fs::write(path, zip_write(&files)).map_err(|e| err("io", format!("write {path}: {e}")))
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
    json!({"guid": n.guid, "title": n.title, "text": n.text, "author": n.author, "date": n.date, "status": n.status,
           "guids": n.guids, "camera": n.camera, "snapshot": n.other.iter().any(|(f, _)| f == "snapshot.png")})
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// `notes`, `add_note`, `resolve_note`, `delete_note` of the model at `model`. `shoot` draws the view of a camera as
/// PNG (`add_note {snapshot: true}`), when the session can.
pub fn op(model: &str, op: &str, v: &Value, shoot: Option<&dyn Fn(&Value) -> Option<Vec<u8>>>) -> Result<Value, ApiErr> {
    let path = bcf_path(model)?;
    let (mut notes, root) = read(&path)?;
    match op {
        "notes" => {
            let want = v.get("status").and_then(|x| x.as_str());
            let list: Vec<Value> = notes.iter().filter(|n| want.is_none_or(|w| n.status == w)).map(note_json).collect();
            Ok(json!({"notes": list, "total": list.len(), "file": path}))
        }
        "add_note" => {
            let text = v.get("text").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).ok_or_else(|| err("bad_args", "add_note needs \"text\""))?;
            let mut n = Note {
                guid: uuid(),
                title: v.get("title").and_then(|x| x.as_str()).map(str::to_string).unwrap_or_else(|| text.chars().take(60).collect()),
                text: text.to_string(),
                author: v.get("author").and_then(|x| x.as_str()).unwrap_or("SikkatuCAD").to_string(),
                date: crate::edit::now_iso(),
                status: "open".into(),
                guids: strings(v, "guids"),
                camera: v.get("camera").filter(|c| c.is_object()).cloned(),
                ..Note::default()
            };
            // a picture of the note's view: the camera of the note, or the model seen whole
            if v.get("snapshot").and_then(|x| x.as_bool()) == Some(true) {
                let cam = n.camera.as_ref().map(|c| {
                    let (p, d) = (&c["position"], &c["direction"]);
                    let f = |a: &Value, i: usize| a[i].as_f64().unwrap_or(0.0);
                    json!({"eye": [f(p, 0), f(p, 1), f(p, 2)], "target": [f(p, 0) + 10.0 * f(d, 0), f(p, 1) + 10.0 * f(d, 1), f(p, 2) + 10.0 * f(d, 2)]})
                });
                match shoot.and_then(|sh| sh(&json!({"camera": cam, "highlight": n.guids, "size": [1024, 768]}))) {
                    Some(png) => n.other.push(("snapshot.png".into(), png)),
                    None => return Err(err("not_supported_for_format", "this session draws no picture for the note")),
                }
            }
            let out = note_json(&n);
            notes.push(n);
            write(&path, &notes, &root)?;
            Ok(json!({"note": out, "total": notes.len(), "file": path}))
        }
        "resolve_note" | "delete_note" => {
            let g = v.get("guid").and_then(|x| x.as_str()).ok_or_else(|| err("bad_args", format!("{op} needs \"guid\"")))?;
            let i = notes.iter().position(|n| n.guid == g).ok_or_else(|| err("not_found", format!("no note {g}")))?;
            if op == "delete_note" {
                notes.remove(i);
            } else {
                notes[i].status = "resolved".into();
                notes[i].modified = crate::edit::now_iso();
                notes[i].modified_by = v.get("author").and_then(|x| x.as_str()).unwrap_or("SikkatuCAD").to_string();
                notes[i].changed = true;
                closed_add(model, g);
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
    let Ok((notes, _)) = bcf_path(model).and_then(|p| read(&p)) else { return };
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
    let (mut notes, root) = read(&path)?;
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
        let added = op(&model, "add_note", &json!({"text": "ours"}), None).unwrap();
        assert_eq!(read_back(&format!("{t}/markup.bcf")).unwrap(), markup.as_bytes());
        assert_eq!(read_back(&format!("{t}/vp1.bcfv")).unwrap(), vp);
        assert_eq!(read_back("project.bcfp").unwrap(), b"<ProjectExtension/>");
        let ours = added["note"]["guid"].as_str().unwrap().to_string();
        let vx = String::from_utf8(read_back(&format!("{ours}/viewpoint.bcfv")).unwrap()).unwrap();
        let vg = attr_of(&vx, "VisualizationInfo", "Guid").unwrap();
        assert_ne!(vg, ours);
        assert!(vg.len() == 36 && vg.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() }), "{vg}");
        // resolving it changes its status and last change only
        op(&model, "resolve_note", &json!({"guid": t, "author": "me"}), None).unwrap();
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
        let m = markup(&n);
        let v = viewpoint(&n);
        assert_eq!(inner(&m, "Title").unwrap(), "T <1>");
        assert_eq!(inner(&m, "Description").unwrap(), "a & b");
        assert_eq!(attr_of(&m, "Topic", "TopicStatus").unwrap(), "Closed");
        assert_eq!(attrs_all(&v, "Component", "IfcGuid"), vec!["0abc".to_string()]);
        assert_eq!(xyz(&v, "CameraViewPoint").unwrap(), [1.0, 2.0, 3.0]);
    }
}
