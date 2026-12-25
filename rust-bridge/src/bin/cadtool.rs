// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Host command-line tool (spec 7.7): the code of the app, without Android.
//
//   cadtool info    FILE                      what is in the file
//   cadtool report  FILE                      mesh_report + validate (IFC)
//   cadtool view    FILE [options]            one picture of the model
//   cadtool viewset FILE SET [options]        a contact sheet of views
//   cadtool get     FILE GUID                 properties of one element
//   cadtool call    FILE 'JSON' [--out F]     any operation of cb_call
//   cadtool bbox    FILE [filters]            box of the whole scene or of a part (see below)
//   cadtool units   FILE                      the unit and the real size in metres, with a verdict
//   cadtool pick    FILE X,Y [view options]   the element under a pixel of the picture `view` would draw
//   cadtool pdf     FILE.pdf [--page N] [--scale 100] --save OUT.dxf   a page of a PDF as a drawing; without --save
//                                             what is on its pages
//   cadtool edit    FILE 'JSON' --save OUT    one edit or edit_batch, then save (--overwrite writes over FILE)
//
// view options:
//   --preset NAME            top front back left right iso_ne iso_nw iso_se iso_sw walk
//   --camera JSON            full camera object, e.g. '{"eye":[0,-20,5],"target":[5,5,2],"fov":50}'
//   --size 1024x768          --out a.png          --labels
//   --section z=1.2          (axis=metres)        --keep above|below
//   --storey NAME            --classes IfcWall,IfcSlab      --selector 'IfcWall, Pset_WallCommon.IsExternal=TRUE'
//   --hide GUID,GUID         --isolate GUID,GUID  --highlight GUID,GUID[:#ff3b30]
//   --color-by class|storey|model|none|property:Pset.Name
//   --fit auto|all           auto (default): frame the main part of a drawing with far-away objects;
//                            all: the full extents
//   --request JSON           a whole request; the options above override it
//   --ids-out FILE           raw u32 LE id buffer      --pick X,Y   the element under a pixel
// bbox filters: --guid G  --selector S  --class C  --layer L  --storey S   (they combine)
// pick: --tolerance PIXELS (default 3)
// viewset: SET is overview | plans | orbit | sections; --frames N  --start DEG  --elevation DEG
//   --wobble DEG (orbit), --axis x|y|z  --count N (sections), --size WxH (per frame),
//   plus the filter / colour options of view.
//
// The JSON of every reply goes to stdout (without the id table; --full keeps it),
// timing and notes go to stderr. Exit 0 = ok, 1 = the operation failed, 2 = bad usage.
use std::ffi::{CStr, CString};
use std::process::exit;
use std::time::Instant;

use cadbridge::view::unpack;
use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn usage(msg: &str) -> ! {
    eprintln!("cadtool: {msg}\nrun `cadtool` without arguments for the list of commands");
    exit(2);
}

struct Session(u64);

impl Session {
    fn open(path: &str) -> Session {
        let c = CString::new(path).unwrap_or_else(|_| usage("path contains a NUL byte"));
        let t = Instant::now();
        let r = take(cb_open(c.as_ptr()));
        match r.parse::<u64>() {
            Ok(id) => {
                eprintln!("opened {path} in {} ms", t.elapsed().as_millis());
                Session(id)
            }
            Err(_) => {
                eprintln!("cadtool: {r}");
                exit(1);
            }
        }
    }

    /// `data` of a request, or the error envelope's text.
    fn call(&self, req: &Value) -> Result<Value, String> {
        let c = CString::new(req.to_string()).unwrap();
        let raw = take(cb_call(self.0, c.as_ptr()));
        let v: Value = serde_json::from_str(&raw).map_err(|e| format!("bad reply ({e}): {raw}"))?;
        if v["ok"] == Value::Bool(true) {
            Ok(v["data"].clone())
        } else {
            Err(format!("{}: {}", v["error"]["code"].as_str().unwrap_or("?"), v["error"]["msg"].as_str().unwrap_or("?")))
        }
    }

    fn bytes(&self, req: &Value) -> Result<Vec<u8>, String> {
        let c = CString::new(req.to_string()).unwrap();
        let buf = cb_call_bytes(self.0, c.as_ptr());
        if buf.ptr.is_null() || buf.len == 0 {
            // the reason is what the same request says through cb_call
            return Err(match self.call(req) {
                Err(e) => e,
                Ok(_) => "the operation returned no bytes".to_string(),
            });
        }
        let out = unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec();
        cb_free_bytes(buf);
        Ok(out)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        cb_close(self.0);
    }
}

fn fail(msg: String) -> ! {
    eprintln!("cadtool: {msg}");
    exit(1);
}

fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap());
}

/// Command-line options after the positional arguments.
struct Opts {
    flags: Vec<(String, Option<String>)>,
}

impl Opts {
    fn parse(args: &[String]) -> Opts {
        const SWITCHES: [&str; 5] = ["--labels", "--full", "--overwrite", "--allow-loss", "--no-validate"];
        let mut flags = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            if !a.starts_with("--") {
                usage(&format!("unexpected argument {a:?}"));
            }
            if SWITCHES.contains(&a.as_str()) {
                flags.push((a.clone(), None));
                i += 1;
            } else {
                let v = args.get(i + 1).unwrap_or_else(|| usage(&format!("{a} needs a value"))).clone();
                flags.push((a.clone(), Some(v)));
                i += 2;
            }
        }
        Opts { flags }
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(k, _)| k == name).and_then(|(_, v)| v.as_deref())
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(k, _)| k == name)
    }
}

fn list(s: &str) -> Value {
    json!(s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>())
}

/// Request JSON from the options (`--request` first, flags override).
fn build_request(op: &str, o: &Opts) -> Value {
    let mut req: Value = match o.get("--request") {
        Some(j) => serde_json::from_str(j).unwrap_or_else(|e| usage(&format!("--request is not JSON: {e}"))),
        None => json!({}),
    };
    req["op"] = json!(op);
    if let Some(s) = o.get("--size") {
        let (w, h) = s.split_once('x').unwrap_or_else(|| usage("--size must be WIDTHxHEIGHT"));
        let n = |t: &str| t.trim().parse::<u64>().unwrap_or_else(|_| usage("--size must be WIDTHxHEIGHT"));
        req["size"] = json!([n(w), n(h)]);
    }
    if let Some(p) = o.get("--preset") {
        req["camera"] = json!({"preset": p});
    }
    if let Some(c) = o.get("--camera") {
        req["camera"] = serde_json::from_str(c).unwrap_or_else(|e| usage(&format!("--camera is not JSON: {e}")));
    }
    if let Some(s) = o.get("--section") {
        let (axis, at) = s.split_once('=').unwrap_or_else(|| usage("--section must be AXIS=METRES, e.g. z=1.2"));
        let at: f64 = at.trim().parse().unwrap_or_else(|_| usage("--section: metres must be a number"));
        req["section"] = json!({"axis": axis.trim(), "at": at, "keep": o.get("--keep").unwrap_or("below")});
    }
    let mut filter = req.get("filter").cloned().unwrap_or_else(|| json!({}));
    if let Some(v) = o.get("--storey") {
        filter["storey"] = json!(v);
    }
    if let Some(v) = o.get("--classes") {
        filter["classes"] = list(v);
    }
    if let Some(v) = o.get("--selector") {
        filter["selector"] = json!(v);
    }
    if let Some(v) = o.get("--hide") {
        filter["hide_guids"] = list(v);
    }
    if let Some(v) = o.get("--isolate") {
        filter["isolate_guids"] = list(v);
    }
    if filter.as_object().is_some_and(|f| !f.is_empty()) {
        req["filter"] = filter;
    }
    if let Some(v) = o.get("--highlight") {
        let (guids, colour) = match v.split_once(':') {
            Some((g, c)) => (g, Some(c)),
            None => (v, None),
        };
        let mut h = json!({"guids": list(guids)});
        if let Some(c) = colour {
            h["color"] = json!(c);
        }
        req["highlight"] = json!([h]);
    }
    if let Some(v) = o.get("--color-by") {
        req["color_by"] = json!(v);
    }
    if o.has("--labels") {
        req["labels"] = json!(true);
    }
    if let Some(v) = o.get("--fit") {
        req["fit"] = json!(v);
    }
    for (flag, key) in [("--guid", "guid"), ("--class", "class"), ("--layer", "layer")] {
        if let Some(v) = o.get(flag) {
            req[key] = json!(v);
        }
    }
    if let Some(v) = o.get("--selector") {
        if op == "bbox" {
            req["selector"] = json!(v);
        }
    }
    if let Some(v) = o.get("--storey") {
        if op == "bbox" {
            req["storey"] = json!(v);
        }
    }
    if let Some(v) = o.get("--tolerance") {
        req["tolerance"] = json!(v.parse::<u64>().unwrap_or_else(|_| usage("--tolerance must be a whole number")));
    }
    for (flag, key) in [("--frames", "frames"), ("--count", "count")] {
        if let Some(v) = o.get(flag) {
            req[key] = json!(v.parse::<u64>().unwrap_or_else(|_| usage(&format!("{flag} must be a whole number"))));
        }
    }
    for (flag, key) in [("--elevation", "elevation"), ("--wobble", "wobble"), ("--start", "start")] {
        if let Some(v) = o.get(flag) {
            req[key] = json!(v.parse::<f64>().unwrap_or_else(|_| usage(&format!("{flag} must be a number"))));
        }
    }
    if let Some(v) = o.get("--set") {
        req["set"] = json!(v);
    }
    if let Some(v) = o.get("--axis") {
        req["axis"] = json!(v);
    }
    req
}

fn write(path: &str, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap_or_else(|e| fail(format!("cannot write {path}: {e}")));
    eprintln!("wrote {path} ({} bytes)", bytes.len());
}

fn strip_ids(mut j: Value, full: bool) -> Value {
    if !full {
        if let Some(ids) = j.get("ids").and_then(|i| i.as_array()) {
            let n = ids.len();
            j["ids"] = json!(format!("<{n} entries; --full to print>"));
        }
    }
    j
}

fn run_view(s: &Session, op: &str, o: &Opts) {
    let req = build_request(op, o);
    let t = Instant::now();
    let bundle = s.bytes(&req).unwrap_or_else(|e| fail(e));
    let ms = t.elapsed().as_millis();
    let parts = unpack(&bundle).unwrap_or_else(|e| fail(format!("bad bundle: {e}")));
    let meta: Value = serde_json::from_slice(parts[0]).unwrap_or_else(|e| fail(format!("bad bundle JSON: {e}")));
    eprintln!("{op} done in {ms} ms ({} bytes)", bundle.len());
    let names: Vec<&str> = meta["parts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let part = |name: &str| names.iter().position(|n| *n == name).and_then(|k| parts.get(k));
    if let Some(png) = part("png") {
        match o.get("--out") {
            Some(path) => write(path, png),
            None => eprintln!("(no --out: the PNG of {} bytes is dropped)", png.len()),
        }
    }
    if let Some(ids) = part("ids") {
        if let Some(path) = o.get("--ids-out") {
            write(path, ids);
        }
        if let Some(xy) = o.get("--pick") {
            let (x, y) = xy.split_once(',').unwrap_or_else(|| usage("--pick must be X,Y"));
            let (x, y): (usize, usize) = (
                x.trim().parse().unwrap_or_else(|_| usage("--pick must be X,Y")),
                y.trim().parse().unwrap_or_else(|_| usage("--pick must be X,Y")),
            );
            let w = meta["width"].as_u64().unwrap_or(0) as usize;
            let h = meta["height"].as_u64().unwrap_or(0) as usize;
            if x >= w || y >= h {
                fail(format!("--pick {x},{y} is outside the {w}x{h} picture"));
            }
            let at = (y * w + x) * 4;
            let id = u32::from_le_bytes(ids[at..at + 4].try_into().unwrap()) as usize;
            let guid = meta["ids"][id].as_str().unwrap_or("");
            let who = meta["top_visible"].as_array().and_then(|a| a.iter().find(|e| e["id"] == id)).cloned();
            println!("{}", json!({"pixel": [x, y], "id": id, "guid": guid, "element": who}));
        }
    }
    print_json(&strip_ids(meta, o.has("--full")));
}

fn info(s: &Session) {
    // IFC models and drawings both answer `info` (phase 5).
    print_json(&s.call(&json!({"op": "info"})).unwrap_or_else(|e| fail(e)));
}

/// What is on the pages of a PDF, or one of them as a drawing.
fn pdf(file: &str, o: &Opts) {
    let path = std::fs::canonicalize(file).unwrap_or_else(|e| fail(format!("{file}: {e}")));
    let core = Session(0);
    let Some(save) = o.get("--save") else {
        return print_json(&core.call(&json!({"op": "pdf_pages", "path": path})).unwrap_or_else(|e| fail(e)));
    };
    let number = |name: &str| o.get(name).map(|t| t.parse::<f64>().unwrap_or_else(|_| usage(&format!("{name} needs a number"))));
    let page = number("--page").map(|n| n as u64);
    let made = core.call(&json!({"op": "new_dxf", "pdf": {"path": path, "page": page, "scale": number("--scale")}})).unwrap_or_else(|e| fail(e));
    let s = Session(made["session"].as_u64().unwrap_or(0));
    let to = std::path::absolute(save).unwrap_or_else(|e| fail(format!("{save}: {e}")));
    s.call(&json!({"op": if save.to_lowercase().ends_with(".dwg") { "save_as_dwg" } else { "save_as_dxf" }, "path": to})).unwrap_or_else(|e| fail(e));
    print_json(&made["pdf"]);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!(
            "usage:\n  cadtool info FILE\n  cadtool report FILE\n  cadtool view FILE [--preset iso_ne] [--out a.png] [--size 1024x768] [--section z=1.2] [--color-by class] ...\n  cadtool viewset FILE overview|plans|orbit|sections [--out sheet.png]\n  cadtool get FILE GUID\n  cadtool call FILE 'JSON' [--out FILE]\n  cadtool bbox FILE [--selector S] [--class C] [--layer L] [--storey S] [--guid G]\n  cadtool units FILE\n  cadtool pick FILE X,Y [view options]\n  cadtool edit FILE 'JSON' --save OUT | --overwrite\n  cadtool pdf FILE.pdf [--page N] [--scale 100] [--save OUT.dxf]\nsee the header of src/bin/cadtool.rs for every option"
        );
        exit(2);
    }
    let (cmd, file) = (args[0].as_str(), args[1].as_str());
    if cmd == "pdf" {
        return pdf(file, &Opts::parse(&args[2..]));
    }
    let s = Session::open(file);
    match cmd {
        "info" => info(&s),
        "report" => {
            let m = s.call(&json!({"op": "mesh_report", "detail": "problems"})).unwrap_or_else(|e| fail(e));
            let v = s.call(&json!({"op": "validate"})).unwrap_or_else(|e| fail(e));
            print_json(&json!({"mesh_report": m, "validate": v}));
        }
        "view" => run_view(&s, "view", &Opts::parse(&args[2..])),
        "viewset" => {
            let set = args.get(2).unwrap_or_else(|| usage("viewset needs a set: overview, plans, orbit or sections"));
            let mut o = Opts::parse(&args[3..]);
            o.flags.push(("--set".into(), Some(set.clone())));
            run_view(&s, "view_set", &o);
        }
        "get" => {
            let guid = args.get(2).unwrap_or_else(|| usage("get needs a GUID"));
            print_json(&s.call(&json!({"op": "get", "guid": guid})).unwrap_or_else(|e| fail(e)));
        }
        "bbox" => {
            let req = build_request("bbox", &Opts::parse(&args[2..]));
            print_json(&s.call(&req).unwrap_or_else(|e| fail(e)));
        }
        "units" => print_json(&s.call(&json!({"op": "units_report"})).unwrap_or_else(|e| fail(e))),
        "pick" => {
            let xy = args.get(2).unwrap_or_else(|| usage("pick needs X,Y"));
            let (x, y) = xy.split_once(',').unwrap_or_else(|| usage("pick needs X,Y"));
            let n = |t: &str| t.trim().parse::<f64>().unwrap_or_else(|_| usage("pick needs X,Y"));
            let mut req = build_request("pick", &Opts::parse(&args[3..]));
            req["at"] = json!([n(x), n(y)]);
            print_json(&s.call(&req).unwrap_or_else(|e| fail(e)));
        }
        "call" => {
            let j = args.get(2).unwrap_or_else(|| usage("call needs a JSON request"));
            let req: Value = serde_json::from_str(j).unwrap_or_else(|e| usage(&format!("request is not JSON: {e}")));
            let o = Opts::parse(&args[3..]);
            let reply = s.call(&req).unwrap_or_else(|e| fail(e));
            if reply["binary"] == Value::Bool(true) {
                let bytes = s.bytes(&req).unwrap_or_else(|e| fail(e));
                match o.get("--out") {
                    Some(path) => write(path, &bytes),
                    None => eprintln!("(binary reply of {} bytes; --out FILE saves it)", bytes.len()),
                }
            }
            print_json(&strip_ids(reply, o.has("--full")));
        }
        "edit" => {
            // `cadtool` keeps no session between runs: the edit and the save of a file go in one command.
            let j = args.get(2).unwrap_or_else(|| usage("edit needs a JSON request ({\"target\",\"action\",\"params\"} or {\"edits\":[...]})"));
            let mut req: Value = serde_json::from_str(j).unwrap_or_else(|e| usage(&format!("request is not JSON: {e}")));
            let o = Opts::parse(&args[3..]);
            let overwrite = o.has("--overwrite");
            if o.get("--save").is_none() && !overwrite {
                usage("edit needs --save OUT (a new file) or --overwrite (write over FILE): nothing is saved otherwise");
            }
            let batch = req.get("edits").is_some();
            req["op"] = json!(if batch { "edit_batch" } else { "edit" });
            if o.has("--no-validate") {
                req["validate"] = json!(false);
            }
            let edited = s.call(&req).unwrap_or_else(|e| fail(e));
            let mut save = json!({"op": "save", "overwrite": overwrite});
            if let Some(out) = o.get("--save") {
                let abs = std::path::absolute(out).unwrap_or_else(|e| usage(&format!("--save {out}: {e}")));
                let lower = out.to_ascii_lowercase();
                if lower.ends_with(".dxf") && !file.to_ascii_lowercase().ends_with(".ifc") {
                    save["op"] = json!("save_as_dxf");
                } else if lower.ends_with(".dwg") && !file.to_ascii_lowercase().ends_with(".ifc") {
                    save["op"] = json!("save_as_dwg");
                }
                save["path"] = json!(abs.to_string_lossy());
            }
            if o.has("--allow-loss") {
                save["allow_loss"] = json!(true);
            }
            let saved = s.call(&save).unwrap_or_else(|e| fail(e));
            print_json(&json!({"edit": edited, "save": saved}));
        }
        other => usage(&format!("unknown command {other:?}")),
    }
}
