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
    status: String,
    guids: Vec<String>,
    camera: Option<Value>,
    /// the files of a topic of another program kept as they were (name, bytes), the markup apart
    other: Vec<(String, Vec<u8>)>,
}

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

fn read(path: &str) -> Result<Vec<Note>, ApiErr> {
    let Ok(bytes) = std::fs::read(path) else { return Ok(Vec::new()) };
    let files = zip_read(&bytes).map_err(|e| err("io", format!("{path}: {e}")))?;
    let mut by_topic: HashMap<String, Vec<(String, Vec<u8>)>> = HashMap::new();
    for (name, data) in files {
        if let Some((dir, file)) = name.split_once('/') {
            by_topic.entry(dir.to_string()).or_default().push((file.to_string(), data));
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
        n.other = files.into_iter().filter(|(f, _)| f != "markup.bcf" && *f != vp_name).collect();
        out.push(n);
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.guid.cmp(&b.guid)));
    Ok(out)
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
        x += &format!("    <ModifiedAuthor>{}</ModifiedAuthor>\n", esc(&n.author));
    }
    x += &format!("    <Description>{}</Description>\n", esc(&n.text));
    x += "  </Topic>\n";
    x += &format!("  <Viewpoints Guid=\"{}\">\n    <Viewpoint>viewpoint.bcfv</Viewpoint>\n", esc(&format!("{}-vp", n.guid)));
    if n.other.iter().any(|(f, _)| f == "snapshot.png") {
        x += "    <Snapshot>snapshot.png</Snapshot>\n";
    }
    x += "  </Viewpoints>\n</Markup>\n";
    x
}

fn viewpoint(n: &Note) -> String {
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<VisualizationInfo Guid=\"{}-vp\">\n", esc(&n.guid));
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

fn write(path: &str, notes: &[Note]) -> Result<(), ApiErr> {
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "bcf.version".into(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Version VersionId=\"2.1\"><DetailedVersion>2.1</DetailedVersion></Version>\n".to_vec(),
    )];
    for n in notes {
        files.push((format!("{}/markup.bcf", n.guid), markup(n).into_bytes()));
        files.push((format!("{}/viewpoint.bcfv", n.guid), viewpoint(n).into_bytes()));
        for (f, d) in &n.other {
            files.push((format!("{}/{f}", n.guid), d.clone()));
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
    let mut notes = read(&path)?;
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
            write(&path, &notes)?;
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
                closed_add(model, g);
            }
            write(&path, &notes)?;
            Ok(json!({"guid": g, "done": op, "total": notes.len()}))
        }
        _ => Err(err("bad_args", format!("unknown op {op}"))),
    }
}

/// `as_notes`: each finding of `model_check` or `mep_check` becomes a note looking at it.
pub fn from_findings(model: &str, reply: &Value, check: &str) -> Result<usize, ApiErr> {
    let path = bcf_path(model)?;
    let mut notes = read(&path)?;
    let mut added = 0;
    for f in reply["findings"].as_array().into_iter().flatten() {
        let code = f["code"].as_str().unwrap_or(check);
        let mut guids = strings(f, "guids");
        if let Some(e) = f["element"].as_str() {
            guids.push(e.to_string());
        }
        let camera = f["at"].as_array().filter(|a| a.len() == 3).map(|a| {
            let p = [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)];
            let d = [-0.5774, 0.5774, -0.5774];
            json!({"position": [p[0] + 5.0, p[1] - 5.0, p[2] + 5.0], "direction": d, "up": [-0.4082, 0.4082, 0.8165], "fov": 60.0})
        });
        notes.push(Note {
            guid: uuid(),
            title: format!("{check}: {code}"),
            text: f["msg"].as_str().unwrap_or("").to_string(),
            author: "SikkatuCAD".into(),
            date: crate::edit::now_iso(),
            status: "open".into(),
            guids,
            camera,
            ..Note::default()
        });
        added += 1;
    }
    if added > 0 {
        write(&path, &notes)?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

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
