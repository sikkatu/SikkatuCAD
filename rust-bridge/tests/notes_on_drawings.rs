// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Notes on a drawing: a place on it, what is drawn there, photographs, a recording, who sees to it and by when. They are
// kept in BCF beside the drawing, so that other programs read them, and they stay at their place whatever happens to the
// drawing afterwards.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::api_global::{call as global, set_dir};
use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

struct Doc(u64);

impl Drop for Doc {
    fn drop(&mut self) {
        cb_close(self.0);
    }
}

impl Doc {
    fn open(path: &Path) -> Doc {
        let id = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr()));
        Doc(id.parse().unwrap_or_else(|_| panic!("{}: {id}", path.display())))
    }

    fn ask(&self, request: Value) -> Value {
        let request = CString::new(request.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, request.as_ptr()))).unwrap()
    }

    #[track_caller]
    fn call(&self, request: Value) -> Value {
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(true), "{request}: {reply}");
        reply["data"].clone()
    }

    #[track_caller]
    fn refused(&self, request: Value) -> String {
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(false), "{request}: {reply}");
        reply["error"]["reason"].as_str().or(reply["error"]["code"].as_str()).unwrap().to_string()
    }

    #[track_caller]
    fn add(&self, more: Value) -> Value {
        let mut r = json!({"op": "add_note"});
        more.as_object().unwrap().iter().for_each(|(k, v)| r[k] = v.clone());
        self.call(r)["note"].clone()
    }

    fn notes(&self) -> Vec<Value> {
        self.call(json!({"op": "notes"}))["notes"].as_array().unwrap().clone()
    }
}

struct Files(PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 8, 0, 8, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1, 0xFF, 0xD9];

impl Files {
    fn new(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("sikkatu-drawing-notes-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        std::fs::write(self.path(name), bytes).unwrap();
        self.path(name)
    }

    fn drawing(&self, name: &str, unit: i16) -> Doc {
        let text = format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5000\n21\n0\n0\nENDSEC\n0\nEOF\n");
        Doc::open(&self.file(name, text.as_bytes()))
    }

    /// The text of a file of a BCF: they are few and small, so its stored or packed bytes are looked for by name.
    fn inside(&self, bcf: &str, name: &str) -> Option<Vec<u8>> {
        let b = std::fs::read(self.path(bcf)).unwrap();
        let two = |i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
        let four = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let mut at = 0;
        while b[at..].starts_with(b"PK\x03\x04") {
            let (method, packed, n, x) = (two(at + 8), four(at + 18), two(at + 26), two(at + 28));
            let from = at + 30 + n + x;
            if b[at + 30..at + 30 + n].ends_with(name.as_bytes()) {
                let data = &b[from..from + packed];
                return Some(if method == 8 { miniz_oxide::inflate::decompress_to_vec(data).unwrap() } else { data.to_vec() });
            }
            at = from + packed;
        }
        None
    }

    fn text(&self, bcf: &str, name: &str) -> String {
        String::from_utf8(self.inside(bcf, name).unwrap_or_else(|| panic!("no {name}"))).unwrap()
    }
}

fn at(n: &Value) -> [f64; 2] {
    [n["at"][0].as_f64().unwrap(), n["at"][1].as_f64().unwrap()]
}

#[test]
fn a_note_is_where_it_was_put_with_all_that_belongs_to_it() {
    let f = Files::new("all");
    let d = f.drawing("plan.dxf", 5);
    let (photo, voice) = (f.file("a.jpg", JPEG), f.file("b.m4a", b"sound"));
    let n = d.add(json!({
        "text": "A crack from the corner of the window up to the ceiling, look behind the paper too", "author": "Anna", "at": [120.5, -33.25],
        "handles": ["1A"], "assigned": "Boris", "due": "2026-12-30", "priority": "High", "photos": [photo, photo], "voice": voice, "seconds": 125.4,
        "shapes": [{"kind": "line", "points": [[0, 0], [10, 0], [10, 5]]}, {"kind": "arrow", "points": [[50, 50], [60, 50]]}],
    }));
    let read = d.notes().remove(0);
    let mut told = n.clone();
    told["n"] = json!(1);
    assert_eq!(read, told, "what is told at once is what is read later");
    assert_eq!(at(&read), [120.5, -33.25]);
    assert_eq!(read["title"], "A crack from the corner of the window up to the ceiling,".trim_end_matches(',').to_string() + "…");
    assert_eq!((&read["assigned"], &read["due"], &read["priority"], &read["handles"]), (&json!("Boris"), &json!("2026-12-30T00:00:00Z"), &json!("High"), &json!(["1A"])));
    assert_eq!(read["lines"][1], json!([10.0, 0.0, 10.0, 5.0]));
    assert_eq!(read["lines"].as_array().unwrap().len(), 2 + 4);
    assert_eq!(read["photos"], json!([{"file": "photo-1.jpg", "bytes": JPEG.len()}, {"file": "photo-2.jpg", "bytes": JPEG.len()}]));
    assert_eq!(read["voice"], json!([{"file": "voice-1.m4a", "said": "2:05", "bytes": 5}]));
    // another program finds the place in metres, seen from above, and the file that it belongs to
    let view = f.text("plan.bcf", "viewpoint.bcfv");
    assert!(view.contains("<OrthogonalCamera>\n    <CameraViewPoint><X>1.205</X><Y>-0.3325</Y>"), "{view}");
    assert!(view.contains("<AuthoringToolId>1A</AuthoringToolId>") && view.contains("<Lines>"));
    let markup = f.text("plan.bcf", "markup.bcf");
    assert!(markup.contains("<Filename>plan.dxf</Filename>") && markup.contains("<AssignedTo>Boris</AssignedTo>"), "{markup}");
    // a photograph comes out as it went in
    let out = f.path("out.jpg");
    d.call(json!({"op": "note_file", "guid": n["guid"], "name": "photo-2.jpg", "path": out}));
    assert_eq!(std::fs::read(out).unwrap(), JPEG);
    assert!(!f.path("plan.bcf.partial").exists());
}

#[test]
fn a_note_goes_on_after_it_was_written() {
    let f = Files::new("edit");
    let d = f.drawing("plan.dxf", 4);
    let (photo, voice) = (f.file("a.jpg", JPEG), f.file("b.ogg", b"sound"));
    let first = d.add(json!({"text": "Move the door", "at": [1000, 1000], "photos": [photo], "shapes": [{"kind": "line", "points": [[1000, 1000], [1500, 1200]]}]}));
    d.add(json!({"text": "Second", "at": [0, 0]}));
    let g = &first["guid"];
    let edit = |more: Value| {
        let mut r = json!({"op": "edit_note", "guid": g});
        more.as_object().unwrap().iter().for_each(|(k, v)| r[k] = v.clone());
        d.call(r)["note"].clone()
    };
    let n = edit(json!({"text": "Move the door by 200", "assigned": "Li", "due": "2027-01-15", "author": "Eva"}));
    assert_eq!((&n["text"], &n["title"], &n["assigned"], &n["due"], &n["modified_by"]), (&json!("Move the door by 200"), &json!("Move the door"), &json!("Li"), &json!("2027-01-15T00:00:00Z"), &json!("Eva")));
    assert_eq!(n["author"], json!("SikkatuCAD"), "who wrote it stays");
    // moved, with what is drawn there
    let n = edit(json!({"at": [2000, 900]}));
    assert_eq!((at(&n), &n["lines"]), ([2000.0, 900.0], &json!([[2000.0, 900.0, 2500.0, 1100.0]])));
    let n = edit(json!({"at": [0, 0], "shapes": []}));
    assert_eq!(n["lines"], json!([]));
    // answers, another photograph, a recording; one taken away
    edit(json!({"comment": "Done on Monday", "author": "Li", "photos": [photo], "voice": voice, "status": "resolved"}));
    let n = edit(json!({"comment": "Not quite", "author": "Eva", "status": "open", "remove": ["photo-1.jpg"], "due": "", "assigned": ""}));
    let said: Vec<_> = n["comments"].as_array().unwrap().iter().map(|c| (c["author"].as_str().unwrap(), c["text"].as_str().unwrap())).collect();
    assert_eq!(said, [("Li", "Done on Monday"), ("Eva", "Not quite")]);
    assert_eq!((&n["status"], &n["photos"][0]["file"], &n["voice"][0]["file"]), (&json!("open"), &json!("photo-2.jpg"), &json!("voice-1.ogg")));
    assert!(n.get("due").is_none() && n.get("assigned").is_none());
    assert!(f.inside("plan.bcf", "photo-1.jpg").is_none(), "what is taken away is not kept in secret");
    // its number did not change
    let all = d.notes();
    assert_eq!((&all[0]["guid"], &all[0]["n"], &all[1]["n"]), (g, &json!(1), &json!(2)));
    let again = d.call(json!({"op": "notes", "status": "open"}));
    assert_eq!(again["total"], json!(2));
}

#[test]
fn a_screen_learns_that_somebody_wrote_a_note() {
    let f = Files::new("stamp");
    let d = f.drawing("plan.dxf", 4);
    let none = d.call(json!({"op": "notes"}));
    assert_eq!(none["total"], json!(0));
    assert_eq!(d.call(json!({"op": "notes", "stamp": none["stamp"]}))["same"], json!(true));
    d.add(json!({"text": "x", "at": [0, 0]}));
    let one = d.call(json!({"op": "notes", "stamp": none["stamp"]}));
    assert_eq!((one.get("same"), &one["total"]), (None, &json!(1)));
    assert_eq!(d.call(json!({"op": "notes", "stamp": one["stamp"]})), json!({"same": true, "stamp": one["stamp"]}));
}

#[test]
fn a_note_stays_at_its_place_when_the_unit_is_set_right() {
    let f = Files::new("unit");
    let d = f.drawing("plan.dxf", 0);
    d.add(json!({"text": "x", "at": [500, 250], "shapes": [{"kind": "line", "points": [[500, 250], [600, 250]]}]}));
    d.call(json!({"op": "edit", "action": "set_units", "params": {"insunits": 5}}));
    let n = d.notes().remove(0);
    assert_eq!((at(&n), &n["lines"][0]), ([500.0, 250.0], &json!([500.0, 250.0, 600.0, 250.0])));
    // moved after that, it is kept in the new unit
    d.call(json!({"op": "edit_note", "guid": n["guid"], "at": [600, 250]}));
    let n = d.notes().remove(0);
    assert_eq!((at(&n), &n["lines"][0]), ([600.0, 250.0], &json!([600.0, 250.0, 700.0, 250.0])));
    assert!(f.text("plan.bcf", "viewpoint.bcfv").contains("<X>6</X>"), "six metres");
}

#[test]
fn a_drawing_that_is_saved_as_its_edited_copy_keeps_its_notes() {
    let f = Files::new("names");
    let d = f.drawing("plan.dxf", 4);
    d.add(json!({"text": "x", "at": [1, 2]}));
    for name in ["plan.edited.dxf", "plan.edited-2.dxf"] {
        std::fs::copy(f.path("plan.dxf"), f.path(name)).unwrap();
        assert_eq!(Doc::open(&f.path(name)).notes().len(), 1, "{name}");
    }
    for name in ["plan.edited-x.dxf", "plan2.dxf", "plan.v2.dxf"] {
        std::fs::copy(f.path("plan.dxf"), f.path(name)).unwrap();
        assert_eq!(Doc::open(&f.path(name)).notes().len(), 0, "{name}");
    }
}

#[test]
fn a_drawing_that_is_read_from_a_copy_has_its_notes_beside_the_file_itself() {
    let f = Files::new("copy");
    std::fs::create_dir_all(f.path("real")).unwrap();
    let d = f.drawing("scene_src.dxf", 4);
    let real = f.path("real/House.dwg");
    d.call(json!({"op": "notes_at", "path": real}));
    d.add(json!({"text": "x", "at": [1, 2]}));
    assert!(f.path("real/House.bcf").is_file() && !f.path("scene_src.bcf").exists());
    assert!(f.text("real/House.bcf", "markup.bcf").contains("<Filename>House.dwg</Filename>"));
    assert_eq!(d.call(json!({"op": "save_as_pdf", "path": f.path("out.pdf"), "notes": true}))["notes"], json!(1));
    // it is for the app alone: an agent does not say where files of the device are
    let reply = global(&json!({"op": "notes_at", "session": d.0, "path": real}).to_string(), true).1;
    assert!(reply.contains("unknown op"), "{reply}");
}

#[test]
fn a_note_can_be_finished_after_the_app_was_taken_away() {
    let f = Files::new("later");
    let ask = |r: Value| -> Value {
        let request = CString::new(r.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(0, request.as_ptr()))).unwrap()
    };
    // the drawing is there, and nobody has it open
    drop(f.drawing("plan.dxf", 6));
    let photo = f.file("a.jpg", JPEG);
    let r = ask(json!({"op": "add_note", "beside": f.path("plan.dxf"), "unit": 1000, "text": "x", "at": [2, 3], "photos": [photo]}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!(f.text("plan.bcf", "viewpoint.bcfv").contains("<X>2</X><Y>3</Y>"));
    let d = Doc::open(&f.path("plan.dxf"));
    let n = d.notes().remove(0);
    assert_eq!((at(&n), &n["photos"][0]["file"]), ([2.0, 3.0], &json!("photo-1.jpg")));
    assert_eq!(ask(json!({"op": "notes", "beside": "plan.dxf"}))["error"]["code"], json!("bad_args"));
    assert_eq!(ask(json!({"op": "notes"}))["error"]["code"], json!("no_session"));
}

#[test]
fn a_model_and_a_drawing_of_one_name_have_their_own_notes_in_one_file() {
    let f = Files::new("both");
    let d = f.drawing("house.dxf", 4);
    let m = global(r#"{"op":"new_ifc","storeys":[{"name":"1","elevation":0}]}"#, true);
    let id = serde_json::from_str::<Value>(&m.1).unwrap()["data"]["session"].as_u64().unwrap();
    let on_model = |mut r: Value| -> Value {
        r["session"] = json!(id);
        let reply: Value = serde_json::from_str(&global(&r.to_string(), true).1).unwrap();
        assert_eq!(reply["ok"], json!(true), "{r}: {reply}");
        reply["data"].clone()
    };
    on_model(json!({"op": "save", "path": f.path("house.ifc")}));
    let m = Doc::open(&f.path("house.ifc"));
    d.add(json!({"text": "on the drawing", "at": [1, 2]}));
    m.add(json!({"text": "on the model", "camera": {"position": [1, 2, 3], "direction": [0, 1, 0], "up": [0, 0, 1], "fov": 60}, "assigned": "Li"}));
    d.add(json!({"text": "on the drawing too", "at": [3, 4]}));
    let titles = |x: &Doc| x.notes().iter().map(|n| (n["n"].as_u64().unwrap(), n["title"].as_str().unwrap().to_string())).collect::<Vec<_>>();
    assert_eq!(titles(&d), [(1, "on the drawing".to_string()), (2, "on the drawing too".to_string())]);
    assert_eq!(titles(&m), [(1, "on the model".to_string())]);
    assert_eq!(m.notes()[0]["assigned"], json!("Li"));
    on_model(json!({"op": "close"}));
}

#[test]
fn what_makes_no_note_is_told_so_and_nothing_is_written() {
    let f = Files::new("refused");
    let d = f.drawing("plan.dxf", 4);
    let (photo, text) = (f.file("a.jpg", JPEG), f.file("t.jpg", b"no picture"));
    let add = |more: Value| {
        let mut r = json!({"op": "add_note", "text": "x", "at": [0, 0]});
        more.as_object().unwrap().iter().for_each(|(k, v)| r[k] = v.clone());
        d.refused(r)
    };
    assert_eq!(add(json!({"text": " "})), "bad_args");
    assert_eq!(add(json!({"at": [1]})), "bad_point");
    assert_eq!(add(json!({"shapes": [{"kind": "cloud", "points": [[0, 0]]}]})), "bad_point");
    assert_eq!(add(json!({"shapes": [{"kind": "star", "points": [[0, 0], [1, 1]]}]})), "no_such_value");
    assert_eq!(add(json!({"photos": [text]})), "not_a_picture");
    assert_eq!(add(json!({"photos": [f.path("none.jpg")]})), "not_found");
    assert_eq!(add(json!({"voice": photo})), "not_a_sound");
    assert_eq!(add(json!({"due": "tomorrow"})), "bad_date");
    assert_eq!(add(json!({"due": "2026-13-01"})), "bad_date");
    assert!(!f.path("plan.bcf").exists());
    // a photograph says enough without words
    let n = d.add(json!({"at": [0, 0], "photos": [photo]}));
    assert!(!n["title"].as_str().unwrap().is_empty());
    let g = &n["guid"];
    let before = std::fs::read(f.path("plan.bcf")).unwrap();
    assert_eq!(d.refused(json!({"op": "edit_note", "guid": "no"})), "not_found");
    assert_eq!(d.refused(json!({"op": "edit_note", "guid": g, "remove": ["photo-9.jpg"]})), "not_found");
    assert_eq!(d.refused(json!({"op": "edit_note", "guid": g, "status": "maybe"})), "no_such_value");
    assert_eq!(d.refused(json!({"op": "note_file", "guid": g, "name": "../plan.dxf", "path": f.path("x")})), "not_found");
    assert_eq!(d.refused(json!({"op": "note_file", "guid": g, "name": "photo-1.jpg", "file": "plan.dxf"})), "bad_args");
    assert_eq!(std::fs::read(f.path("plan.bcf")).unwrap(), before);
}

#[test]
fn an_agent_writes_and_reads_notes_by_the_names_of_files() {
    let f = Files::new("agent");
    set_dir(f.0.to_str().unwrap()).unwrap();
    drop(f.drawing("plan.dxf", 4));
    f.file("a.jpg", JPEG);
    let ask = |r: Value| -> Value { serde_json::from_str(&global(&r.to_string(), false).1).unwrap() };
    let s = ask(json!({"op": "open", "file": "plan.dxf"}))["data"]["session"].clone();
    let r = ask(json!({"op": "add_note", "session": s, "text": "x", "at": [0, 0], "photos": ["a.jpg"]}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let g = r["data"]["note"]["guid"].clone();
    // not a file of the device
    let r = ask(json!({"op": "add_note", "session": s, "text": "x", "at": [0, 0], "photos": [f.path("a.jpg")]}));
    assert_eq!(r["error"]["code"], json!("bad_args"), "{r}");
    let r = ask(json!({"op": "note_file", "session": s, "guid": g, "name": "photo-1.jpg", "file": "copy.jpg"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(std::fs::read(f.path("copy.jpg")).unwrap(), JPEG);
    let r = ask(json!({"op": "save_as_pdf", "session": s, "file": "plan.pdf", "notes": true}));
    assert_eq!((&r["ok"], &r["data"]["notes"]), (&json!(true), &json!(1)), "{r}");
    assert!(std::fs::read(f.path("plan.pdf")).unwrap().starts_with(b"%PDF-1.7"));
    ask(json!({"op": "close", "session": s}));
}
