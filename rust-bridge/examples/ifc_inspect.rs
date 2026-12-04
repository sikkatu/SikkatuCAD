// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Command-line look at an IFC file through the same C ABI the app uses.
//
//   cargo run --release --example ifc_inspect -- FILE.ifc
//       info + mesh_report (problems only) + validate, one after another
//   cargo run --release --example ifc_inspect -- FILE.ifc '{"op":"find","selector":"IfcDoor"}' ...
//       any number of JSON requests (see docs/NOTES.md for the operations)
//   cargo run --release --example ifc_inspect -- FILE.ifc --glb OUT.glb [--up z]
//       write the model as a GLB file (open it in any glTF viewer)
//
// Output: one block per request, pretty JSON cut after 60 lines unless FULL=1
// (the default `info` also lists only the five biggest classes).
use std::ffi::{CStr, CString};
use std::time::Instant;

use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};

fn take(p: *mut std::os::raw::c_char) -> String {
    if p.is_null() {
        return "ERR:null".into();
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first() else {
        eprintln!("usage: ifc_inspect FILE.ifc [REQUEST_JSON ...] | FILE.ifc --glb OUT.glb [--up z]");
        std::process::exit(2);
    };
    let t = Instant::now();
    let opened = take(cb_open(CString::new(file.as_str()).unwrap().as_ptr()));
    let Ok(id) = opened.parse::<u64>() else {
        eprintln!("{opened}");
        std::process::exit(1);
    };
    eprintln!("opened {file} as session {id} in {} ms", t.elapsed().as_millis());

    if args.get(1).map(String::as_str) == Some("--glb") {
        let Some(out) = args.get(2) else {
            eprintln!("--glb needs an output path");
            std::process::exit(2);
        };
        let up = if args.get(3).map(String::as_str) == Some("--up") {
            args.get(4).cloned().unwrap_or_else(|| "y".into())
        } else {
            "y".into()
        };
        let req = CString::new(format!(r#"{{"op":"glb","up":"{up}"}}"#)).unwrap();
        let t = Instant::now();
        let buf = cb_call_bytes(id, req.as_ptr());
        if buf.ptr.is_null() || buf.len == 0 {
            // The reason is what the same request returns through cb_call.
            eprintln!("glb failed: {}", take(cb_call(id, req.as_ptr())));
            cb_close(id);
            std::process::exit(1);
        }
        let bytes = unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec();
        cb_free_bytes(buf);
        std::fs::write(out, &bytes).expect("write glb");
        println!("{out}: {} bytes, up={up}, {} ms", bytes.len(), t.elapsed().as_millis());
        cb_close(id);
        return;
    }

    let default_run = args.len() == 1;
    let requests: Vec<String> = if !default_run {
        args[1..].to_vec()
    } else {
        vec![
            r#"{"op":"info"}"#.into(),
            r#"{"op":"mesh_report","detail":"problems"}"#.into(),
            r#"{"op":"validate"}"#.into(),
        ]
    };
    let full = std::env::var("FULL").is_ok();
    for r in requests {
        let t = Instant::now();
        let reply = take(cb_call(id, CString::new(r.as_str()).unwrap().as_ptr()));
        let ms = t.elapsed().as_millis();
        let pretty = serde_json::from_str::<serde_json::Value>(&reply)
            .map(|mut v| {
                // The default view keeps `info` readable: five biggest classes only.
                if default_run && !full {
                    if let Some(c) = v
                        .get_mut("data")
                        .and_then(|d| d.get_mut("classes"))
                        .and_then(|c| c.as_array_mut())
                    {
                        c.truncate(5);
                    }
                }
                v
            })
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or(reply);
        let lines: Vec<&str> = pretty.lines().collect();
        println!("--- {r} ({ms} ms, {} bytes)", pretty.len());
        let shown = if full { lines.len() } else { lines.len().min(60) };
        println!("{}", lines[..shown].join("\n"));
        if shown < lines.len() {
            println!("... {} more lines (FULL=1 shows everything)", lines.len() - shown);
        }
    }
    cb_close(id);
}
