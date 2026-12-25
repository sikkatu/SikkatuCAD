// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! BCF 3.0 beside BCF 2.1. The notes know one form, that of 2.1; a file of 3.0 is brought into it when it is read and
//! goes back to its own when it is written, so it stays what it was.
//!
//! What 3.0 has otherwise: comments and viewpoints lie inside the topic and every list has an element round it; files that
//! belong to a topic lie in `documents` with their names in `documents.xml`; a camera tells the shape of its picture.
use crate::note_parts::{children, within, Element};
use crate::notes::{attr_of, esc, inner, unesc};

type Files = Vec<(String, Vec<u8>)>;

/// The lists of a topic: the element round them in 3.0, one of them in 3.0, one of them in 2.1.
const LISTS: [(&str, &str, &str); 4] = [
    ("ReferenceLinks", "ReferenceLink", "ReferenceLink"),
    ("Labels", "Label", "Labels"),
    ("DocumentReferences", "DocumentReference", "DocumentReference"),
    ("RelatedTopics", "RelatedTopic", "RelatedTopic"),
];

/// Whether the archive is of BCF 3.
pub(crate) fn is_3(files: &[(String, Vec<u8>)]) -> bool {
    let version = files.iter().find(|f| f.0 == "bcf.version").map(|f| String::from_utf8_lossy(&f.1).into_owned());
    version.and_then(|v| attr_of(&v, "Version", "VersionId")).is_some_and(|v| v.starts_with('3'))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The element of `x` with another name.
fn renamed(x: &str, e: &Element, name: &str) -> String {
    let head = &x[e.start + 1 + e.name.len()..e.body[0]];
    match e.body[1] {
        end if end > e.body[0] || e.end > e.body[0] => format!("<{name}{head}{}</{name}>", &x[e.body[0]..end]),
        _ => format!("<{name}{head}"),
    }
}

/// `x` with what stands between `r[0]` and `r[1]` made of these lines.
fn with(x: &str, r: [usize; 2], lines: &[String], indent: &str) -> String {
    let body: String = lines.iter().map(|l| format!("\n{indent}{l}")).collect();
    format!("{}{body}\n{}{}", &x[..r[0]], &indent[2..], &x[r[1]..])
}

/// The files of BCF 3.0 as those of 2.1; `bcf.version` stays and tells what they were.
pub(crate) fn from_3(files: Files) -> Files {
    // the names of the documents and their bytes
    let list = files.iter().find(|f| f.0 == "documents.xml").map(|f| text(&f.1)).unwrap_or_default();
    let mut names: Vec<(String, String)> = Vec::new();
    for path in [&["DocumentInfo", "Documents"][..], &["DocumentInfo"][..]] {
        if let Some(r) = within(&list, path) {
            for d in children(&list, r[0], r[1]).iter().filter(|e| e.name == "Document") {
                let own = &list[d.start..d.end];
                if let (Some(g), Some(n)) = (attr_of(own, "Document", "Guid"), inner(own, "Filename")) {
                    names.push((g, unesc(&n)));
                }
            }
        }
    }
    let bytes_of = |guid: &str| files.iter().find(|f| f.0.strip_prefix("documents/").is_some_and(|n| n.eq_ignore_ascii_case(guid))).map(|f| f.1.clone());
    let mut out: Files = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for (name, data) in &files {
        let Some(dir) = name.strip_suffix("/markup.bcf") else { continue };
        let mut brought: Files = Vec::new();
        let document = |x: &str| -> String {
            let guid = attr_of(x, "DocumentReference", "Guid").unwrap_or_default();
            let said = inner(x, "Description").map(|d| format!("<Description>{d}</Description>")).unwrap_or_default();
            let (outside, to) = match inner(x, "DocumentGuid") {
                Some(g) => (false, names.iter().find(|n| n.0.eq_ignore_ascii_case(g.trim())).map_or(g.trim().to_string(), |n| n.1.clone())),
                None => (true, inner(x, "Url").map(|u| unesc(&u)).unwrap_or_default()),
            };
            format!("<DocumentReference Guid=\"{}\" isExternal=\"{outside}\"><ReferencedDocument>{}</ReferencedDocument>{said}</DocumentReference>", esc(&guid), esc(&to))
        };
        let x = text(data);
        for d in listed(&x, "DocumentReferences") {
            let Some(g) = inner(&d, "DocumentGuid").map(|g| g.trim().to_string()) else { continue };
            if let (Some(n), Some(b)) = (names.iter().find(|n| n.0.eq_ignore_ascii_case(&g)), bytes_of(&g)) {
                brought.push((format!("{dir}/{}", n.1), b));
                used.push(format!("documents/{g}").to_ascii_lowercase());
            }
        }
        out.push((name.clone(), markup_2(&x, document).into_bytes()));
        out.extend(brought);
    }
    // the documents that a topic has taken are its files now
    out.extend(files.iter().filter(|f| !f.0.ends_with("/markup.bcf") && f.0 != "documents.xml" && !used.contains(&f.0.to_ascii_lowercase())).cloned());
    out
}

/// The elements of a list of the topic, as they stand in the file.
fn listed(x: &str, list: &str) -> Vec<String> {
    let Some(r) = within(x, &["Markup", "Topic", list]) else { return Vec::new() };
    children(x, r[0], r[1]).iter().map(|e| x[e.start..e.end].to_string()).collect()
}

fn markup_2(x: &str, document: impl Fn(&str) -> String) -> String {
    let Some(topic) = within(x, &["Markup", "Topic"]) else { return x.to_string() };
    let (mut own, mut after, mut shots) = (Vec::new(), Vec::new(), Vec::new());
    for e in children(x, topic[0], topic[1]) {
        let raw = || x[e.start..e.end].to_string();
        let inside = || children(x, e.body[0], e.body[1]);
        match e.name.as_str() {
            "Comments" => after.extend(inside().iter().map(|c| x[c.start..c.end].to_string())),
            "Viewpoints" => shots.extend(inside().iter().map(|c| renamed(x, c, "Viewpoints"))),
            "DocumentReferences" => own.extend(inside().iter().map(|c| document(&x[c.start..c.end]))),
            name => match LISTS.iter().find(|l| l.0 == name) {
                Some(l) => own.extend(inside().iter().map(|c| renamed(x, c, l.2))),
                None => own.push(raw()),
            },
        }
    }
    after.extend(shots);
    let rest: String = after.iter().map(|a| format!("\n  {a}")).collect();
    let mut y = with(x, topic, &own, "    ");
    if let Some(at) = y.rfind("</Topic>").map(|i| i + "</Topic>".len()) {
        y.insert_str(at, &rest);
    }
    // the files of the header have an element round them in 3.0
    match within(&y, &["Markup", "Header", "Files"]).zip(within(&y, &["Markup", "Header"])) {
        Some((files, header)) => {
            let list: Vec<String> = children(&y, files[0], files[1]).iter().map(|f| y[f.start..f.end].replace("IsExternal=", "isExternal=")).collect();
            with(&y, header, &list, "    ")
        }
        None => y,
    }
}

/// The files of BCF 2.1 as those of 3.0.
pub(crate) fn to_3(files: Files) -> Files {
    let mut out: Files = vec![("bcf.version".into(), b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Version VersionId=\"3.0\"/>\n".to_vec())];
    let mut documents: Vec<(String, String, Vec<u8>)> = Vec::new();
    let mut rest: Files = files;
    let markups: Files = rest.iter().filter(|f| f.0.ends_with("/markup.bcf")).cloned().collect();
    let mut changed: Files = Vec::new();
    for (name, data) in &markups {
        let dir = name.trim_end_matches("markup.bcf").to_string();
        let document = |x: &str| -> String {
            let guid = attr_of(x, "DocumentReference", "Guid").unwrap_or_default();
            let file = inner(x, "ReferencedDocument").map(|n| unesc(&n)).unwrap_or_default();
            let said = inner(x, "Description").map(|d| format!("<Description>{d}</Description>")).unwrap_or_default();
            let bare = file.rsplit(['/', '\\']).next().unwrap_or(&file).to_string();
            let own = format!("{dir}{bare}");
            let to = match rest.iter().position(|f| f.0 == own) {
                Some(i) => {
                    let (_, bytes) = rest.remove(i);
                    documents.push((guid.clone(), bare, bytes));
                    format!("<DocumentGuid>{}</DocumentGuid>", esc(&guid))
                }
                None => format!("<Url>{}</Url>", esc(&file)),
            };
            format!("<DocumentReference Guid=\"{}\">{to}{said}</DocumentReference>", esc(&guid))
        };
        changed.push((name.clone(), markup_3(&text(data), document).into_bytes()));
    }
    for (name, data) in rest {
        match changed.iter().position(|c| c.0 == name) {
            Some(i) => out.push(changed.remove(i)),
            None if name == "bcf.version" || name == "project.bcfp" && !text(&data).contains("<ProjectInfo") => {}
            None if name.ends_with(".bcfv") => out.push((name, camera_3(&text(&data)).into_bytes())),
            None => out.push((name, data)),
        }
    }
    if !out.iter().any(|f| f.0 == "extensions.xml") {
        let words = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Extensions>\n  <TopicTypes>\n    <TopicType>Issue</TopicType>\n  </TopicTypes>\n  <TopicStatuses>\n    <TopicStatus>Open</TopicStatus>\n    <TopicStatus>Closed</TopicStatus>\n  </TopicStatuses>\n</Extensions>\n";
        out.push(("extensions.xml".into(), words.as_bytes().to_vec()));
    }
    if !documents.is_empty() {
        let list: String = documents.iter().map(|(g, n, _)| format!("    <Document Guid=\"{}\">\n      <Filename>{}</Filename>\n    </Document>\n", esc(g), esc(n))).collect();
        out.push(("documents.xml".into(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<DocumentInfo>\n  <Documents>\n{list}  </Documents>\n</DocumentInfo>\n").into_bytes()));
        out.extend(documents.into_iter().map(|(g, _, b)| (format!("documents/{g}"), b)));
    }
    out
}

fn markup_3(x: &str, mut document: impl FnMut(&str) -> String) -> String {
    let (Some(all), Some(topic)) = (within(x, &["Markup"]), within(x, &["Markup", "Topic"])) else { return x.to_string() };
    let mut own: Vec<String> = Vec::new();
    // the list that is open: its place in LISTS and its elements
    let mut open: Option<(usize, Vec<String>)> = None;
    let close = |open: &mut Option<(usize, Vec<String>)>, own: &mut Vec<String>| {
        if let Some((l, items)) = open.take() {
            own.push(format!("<{0}>\n      {1}\n    </{0}>", LISTS[l].0, items.join("\n      ")));
        }
    };
    for e in children(x, topic[0], topic[1]) {
        let kind = LISTS.iter().position(|l| l.2 == e.name);
        if open.as_ref().is_some_and(|o| Some(o.0) != kind) {
            close(&mut open, &mut own);
        }
        match kind {
            None => own.push(x[e.start..e.end].to_string()),
            Some(l) => {
                let item = if LISTS[l].0 == "DocumentReferences" { document(&x[e.start..e.end]) } else { renamed(x, &e, LISTS[l].1) };
                open.get_or_insert((l, Vec::new())).1.push(item);
            }
        }
    }
    close(&mut open, &mut own);
    let beside = children(x, all[0], all[1]);
    for (name, list, one) in [("Comment", "Comments", "Comment"), ("Viewpoints", "Viewpoints", "ViewPoint")] {
        let items: Vec<String> = beside.iter().filter(|e| e.name == name).map(|e| renamed(x, e, one)).collect();
        if !items.is_empty() {
            own.push(format!("<{list}>\n      {}\n    </{list}>", items.join("\n      ")));
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for e in &beside {
        match e.name.as_str() {
            "Header" => {
                let files: Vec<String> = children(x, e.body[0], e.body[1]).iter().map(|f| x[f.start..f.end].replace("isExternal=", "IsExternal=")).collect();
                parts.push(format!("<Header>\n    <Files>\n      {}\n    </Files>\n  </Header>", files.join("\n      ")));
            }
            "Topic" => parts.push(with(&x[e.start..e.end], [topic[0] - e.start, topic[1] - e.start], &own, "    ")),
            "Comment" | "Viewpoints" => {}
            _ => parts.push(x[e.start..e.end].to_string()),
        }
    }
    let body: String = parts.iter().map(|p| format!("\n  {p}")).collect();
    format!("{}{body}\n{}", &x[..all[0]], &x[all[1]..])
}

/// A viewpoint with the shape of its picture, which 3.0 wants of every camera.
fn camera_3(x: &str) -> String {
    let mut out = x.to_string();
    for (camera, last) in [("PerspectiveCamera", "</FieldOfView>"), ("OrthogonalCamera", "</ViewToWorldScale>")] {
        let Some(from) = out.find(&format!("<{camera}")) else { continue };
        let Some(to) = out[from..].find(&format!("</{camera}>")).map(|i| from + i) else { continue };
        if out[from..to].contains("<AspectRatio>") {
            continue;
        }
        if let Some(at) = out[from..to].find(last).map(|i| from + i + last.len()) {
            out.insert_str(at, "\n    <AspectRatio>1.333333</AspectRatio>");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{op, zip_read_some, zip_write, Desk};
    use serde_json::json;

    /// A topic of BCF 3.0 as other programs write it: lists with an element round them, a document of the project.
    const MARKUP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Markup>
  <Header>
    <Files>
      <File IfcProject="0hN1DTDXvAdPKvYLK3qO5H" IsExternal="true"><Filename>house.ifc</Filename></File>
    </Files>
  </Header>
  <Topic Guid="11111111-2222-4333-8444-555555555555" TopicType="Clash" TopicStatus="Open" ServerAssignedId="A-7">
    <ReferenceLinks>
      <ReferenceLink>https://example.org/7</ReferenceLink>
    </ReferenceLinks>
    <Title>Pipe &amp; beam</Title>
    <Labels>
      <Label>MEP</Label>
      <Label>Structure</Label>
    </Labels>
    <CreationDate>2026-05-01T10:00:00Z</CreationDate>
    <CreationAuthor>anna</CreationAuthor>
    <Description>The pipe goes through the beam</Description>
    <DocumentReferences>
      <DocumentReference Guid="aaaaaaaa-0000-4000-8000-000000000001"><DocumentGuid>bbbbbbbb-0000-4000-8000-000000000002</DocumentGuid><Description>said on site</Description></DocumentReference>
      <DocumentReference Guid="aaaaaaaa-0000-4000-8000-000000000003"><Url>https://example.org/plan.pdf</Url></DocumentReference>
    </DocumentReferences>
    <RelatedTopics>
      <RelatedTopic Guid="99999999-2222-4333-8444-555555555555"/>
    </RelatedTopics>
    <Comments>
      <Comment Guid="cccccccc-0000-4000-8000-000000000001"><Date>2026-05-02T10:00:00Z</Date><Author>boris</Author><Comment>Lower it</Comment></Comment>
    </Comments>
    <Viewpoints>
      <ViewPoint Guid="dddddddd-0000-4000-8000-000000000001"><Viewpoint>v1.bcfv</Viewpoint><Snapshot>v1.png</Snapshot></ViewPoint>
      <ViewPoint Guid="dddddddd-0000-4000-8000-000000000002"><Snapshot>photo.jpg</Snapshot></ViewPoint>
    </Viewpoints>
  </Topic>
</Markup>
"#;
    const VIEW: &str = r#"<VisualizationInfo Guid="dddddddd-0000-4000-8000-000000000001"><Components><Selection><Component IfcGuid="0hN1DTDXvAdPKvYLK3qO5A"/></Selection><Visibility DefaultVisibility="true"/></Components><PerspectiveCamera><CameraViewPoint><X>1</X><Y>2</Y><Z>3</Z></CameraViewPoint><CameraDirection><X>0</X><Y>1</Y><Z>0</Z></CameraDirection><CameraUpVector><X>0</X><Y>0</Y><Z>1</Z></CameraUpVector><FieldOfView>50</FieldOfView><AspectRatio>1.5</AspectRatio></PerspectiveCamera></VisualizationInfo>"#;

    fn sample() -> Files {
        let dir = "11111111-2222-4333-8444-555555555555";
        let f = |n: String, d: &[u8]| (n, d.to_vec());
        vec![
            f("bcf.version".into(), br#"<Version VersionId="3.0"/>"#),
            f("extensions.xml".into(), b"<Extensions><Stages><Stage>Site</Stage></Stages></Extensions>"),
            f("documents.xml".into(), br#"<DocumentInfo><Documents><Document Guid="bbbbbbbb-0000-4000-8000-000000000002"><Filename>voice-1.m4a</Filename></Document></Documents></DocumentInfo>"#),
            f("documents/bbbbbbbb-0000-4000-8000-000000000002".into(), b"sound"),
            f(format!("{dir}/markup.bcf"), MARKUP.as_bytes()),
            f(format!("{dir}/v1.bcfv"), VIEW.as_bytes()),
            f(format!("{dir}/v1.png"), b"view"),
            f(format!("{dir}/photo.jpg"), b"photo"),
        ]
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
        &files.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("no {name} in {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>())).1
    }

    #[test]
    fn a_file_of_3_is_read_and_stays_one() {
        let dir = std::env::temp_dir().join(format!("sikkatu-bcf3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (model, bcf) = (dir.join("house.ifc").to_string_lossy().into_owned(), dir.join("house.bcf"));
        std::fs::write(&bcf, zip_write(&sample())).unwrap();
        let desk = Desk { path: &model, beside: &model, unit: None, shoot: &|_| None, fetch: &|f| Ok(std::fs::read(f).unwrap()), target: &|v| Ok(v["path"].as_str().unwrap().into()) };
        let all = op(&desk, "notes", &json!({})).unwrap();
        let n = &all["notes"][0];
        assert_eq!((&n["title"], &n["author"], &n["status"]), (&json!("Pipe & beam"), &json!("anna"), &json!("open")), "{n}");
        assert_eq!(n["guids"], json!(["0hN1DTDXvAdPKvYLK3qO5A"]));
        assert_eq!(n["camera"]["position"], json!([1.0, 2.0, 3.0]));
        assert_eq!(n["comments"][0]["text"], "Lower it");
        assert_eq!(n["photos"][0]["file"], "photo.jpg", "{n}");
        assert_eq!(n["voice"][0]["file"], "voice-1.m4a", "{n}");

        // answered: the file is of 3.0 as before, with all that was in it
        op(&desk, "edit_note", &json!({"guid": n["guid"], "comment": "Done", "author": "vera"})).unwrap();
        let files = zip_read_some(&std::fs::read(&bcf).unwrap(), |_| true).unwrap();
        assert!(is_3(&files));
        assert!(text(file(&files, "extensions.xml")).contains("<Stage>Site</Stage>"));
        let x = text(file(&files, "11111111-2222-4333-8444-555555555555/markup.bcf"));
        let root = crate::xml::read(x.as_bytes()).unwrap();
        let topic = root.child("Topic").unwrap();
        let order: Vec<&str> = topic.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(order, ["ReferenceLinks", "Title", "Labels", "CreationDate", "CreationAuthor", "ModifiedDate", "ModifiedAuthor", "Description", "DocumentReferences", "RelatedTopics", "Comments", "Viewpoints"], "{x}");
        assert_eq!(topic.attr("ServerAssignedId"), Some("A-7"));
        assert_eq!(root.child("Header").unwrap().child("Files").unwrap().child("File").unwrap().attr("IsExternal"), Some("true"));
        assert_eq!(topic.child("Labels").unwrap().children.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["MEP", "Structure"]);
        assert_eq!(topic.child("Comments").unwrap().children.iter().filter_map(|c| c.words("Comment")).collect::<Vec<_>>(), ["Lower it", "Done"]);
        assert_eq!(topic.child("Viewpoints").unwrap().children.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["ViewPoint", "ViewPoint"]);
        let refs = topic.child("DocumentReferences").unwrap();
        assert_eq!(refs.children[1].words("Url").as_deref(), Some("https://example.org/plan.pdf"));
        let guid = refs.children[0].words("DocumentGuid").unwrap();
        assert_eq!(file(&files, &format!("documents/{guid}")), b"sound");
        assert!(text(file(&files, "documents.xml")).contains("voice-1.m4a"));

        // a copy in 2.1 for a program that reads no other, and back again
        let copy = dir.join("copy.bcf");
        op(&desk, "notes_copy", &json!({"version": "2.1", "path": copy.to_string_lossy()})).unwrap();
        let old = zip_read_some(&std::fs::read(&copy).unwrap(), |_| true).unwrap();
        assert!(!is_3(&old) && !old.iter().any(|f| f.0 == "extensions.xml" || f.0 == "documents.xml"));
        let root = crate::xml::read(file(&old, "11111111-2222-4333-8444-555555555555/markup.bcf")).unwrap();
        assert_eq!(root.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Header", "Topic", "Comment", "Comment", "Viewpoints", "Viewpoints"]);
        assert_eq!(root.child("Header").unwrap().child("File").unwrap().attr("isExternal"), Some("true"));
        assert_eq!(file(&old, "11111111-2222-4333-8444-555555555555/voice-1.m4a"), b"sound");
        assert_eq!(op(&desk, "notes_copy", &json!({"version": "4", "path": copy.to_string_lossy()})).unwrap_err().0, "bad_args");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_camera_of_ours_gets_the_shape_that_3_wants() {
        let x = camera_3("<V><PerspectiveCamera>\n    <FieldOfView>60</FieldOfView>\n  </PerspectiveCamera></V>");
        assert!(x.contains("</FieldOfView>\n    <AspectRatio>1.333333</AspectRatio>\n  </PerspectiveCamera>"), "{x}");
        assert_eq!(camera_3(VIEW), VIEW);
    }
}
