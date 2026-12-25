// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The files that a drawing refers to: pictures, sheets of a PDF, other drawings. The path in the drawing is that of the
//! computer where it was made, so the file is looked for beside the drawing and in the folders below it.
//!
//! The scene of a drawing is built in many places that only have the document. Where its file lies is told once, by the
//! session that works on this thread ([`enter`]).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use acadrust::CadDocument;

/// How many folders deep a file is looked for, and how many entries of folders are looked at.
const DEEP: usize = 3;
const MOST_ENTRIES: usize = 5000;
/// A drawing that another one refers to is not read when it is larger, in bytes.
const LARGEST: u64 = 200_000_000;
/// How far drawings may refer to drawings that refer to others.
const DEEPEST: usize = 6;
/// How many drawings that others refer to are kept in the memory.
const KEPT: usize = 4;

thread_local! {
    /// The drawing that is worked on, then the one it refers to that is being drawn into it, and so on.
    static AT: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// From now on this thread works on the drawing that lies at `path`; an empty path is a drawing without a file.
pub(crate) fn enter(path: &str) {
    let file = Some(PathBuf::from(path)).filter(|p| !path.is_empty() && p.parent().is_some());
    AT.with(|at| at.replace(file.into_iter().collect()));
}

/// Runs `f` while the drawing at `path`, which the present one refers to, is drawn into it. `None`: they are nested too
/// deep.
pub(crate) fn within<R>(path: &Path, f: impl FnOnce() -> R) -> Option<R> {
    if AT.with(|at| at.borrow().len()) > DEEPEST {
        return None;
    }
    AT.with(|at| at.borrow_mut().push(path.to_path_buf()));
    let out = f();
    AT.with(|at| at.borrow_mut().pop());
    Some(out)
}

/// The file that is meant by `said`, a path as the drawing has it.
pub(crate) fn find(said: &str) -> Option<PathBuf> {
    let open = AT.with(|at| at.borrow().clone());
    let home = open.last()?.parent()?;
    let parts: Vec<&str> = said.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != ".." && !p.ends_with(':')).collect();
    let name = *parts.last()?;
    // the longest end of the path that is there
    for from in 0..parts.len() {
        let p = parts[from..].iter().fold(home.to_path_buf(), |p, x| p.join(x));
        if p.is_file() && !open.contains(&p) {
            return Some(p);
        }
    }
    let mut left = MOST_ENTRIES;
    look_for(home, name, DEEP, &mut left).filter(|p| !open.contains(p))
}

/// A file of this name, whatever the case of its letters, in `dir` or below; the nearest one.
fn look_for(dir: &Path, name: &str, deep: usize, left: &mut usize) -> Option<PathBuf> {
    let mut below = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        *left = left.checked_sub(1)?;
        let own = e.file_name();
        let own = own.to_string_lossy();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_file() && own.to_lowercase() == name.to_lowercase() {
            return Some(e.path());
        }
        if kind.is_dir() && !own.starts_with('.') {
            below.push(e.path());
        }
    }
    if deep == 0 {
        return None;
    }
    below.sort();
    below.iter().find_map(|d| look_for(d, name, deep - 1, left))
}

/// A file as it was when it was read: its path, length and time, and the page of a PDF.
type Stamp = (PathBuf, u64, Option<std::time::SystemTime>, usize);

static READ: Mutex<Vec<(Stamp, Arc<CadDocument>)>> = Mutex::new(Vec::new());

/// The drawing at `path`; `None` when it does not read as one.
pub(crate) fn drawing(path: &Path) -> Option<Arc<CadDocument>> {
    read(path, 0, |bytes| {
        let is_dwg = bytes.starts_with(b"AC10");
        crate::cad_read::read(bytes, is_dwg).ok()
    })
}

/// A page of the PDF at `path` as a drawing in millimetres of the paper; the first page is 1.
pub(crate) fn pdf_page(path: &Path, page: usize) -> Option<Arc<CadDocument>> {
    read(path, page, |bytes| crate::pdf_read::plain_page(bytes, page))
}

fn read(path: &Path, page: usize, make: impl FnOnce(Vec<u8>) -> Option<CadDocument> + std::panic::UnwindSafe) -> Option<Arc<CadDocument>> {
    let facts = std::fs::metadata(path).ok()?;
    if facts.len() > LARGEST {
        return None;
    }
    let stamp: Stamp = (path.to_path_buf(), facts.len(), facts.modified().ok(), page);
    if let Some((_, doc)) = crate::sessions::lock(&READ).iter().find(|(s, _)| *s == stamp) {
        return Some(Arc::clone(doc));
    }
    let bytes = std::fs::read(path).ok()?;
    let doc = std::panic::catch_unwind(|| make(bytes)).ok()??;
    let doc = Arc::new(doc);
    let mut kept = crate::sessions::lock(&READ);
    kept.retain(|(s, _)| s.0 != stamp.0 || s.3 != stamp.3);
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((stamp, Arc::clone(&doc)));
    Some(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_found_beside_the_drawing_and_below_it() {
        let home = std::env::temp_dir().join(format!("cadbridge_around_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("xref/walls")).unwrap();
        for f in ["plan.dwg", "Logo.PNG", "xref/walls/grid.dwg", "xref/plan.dwg"] {
            std::fs::write(home.join(f), b"x").unwrap();
        }
        enter(home.join("plan.dwg").to_str().unwrap());
        let of = |said: &str| find(said).map(|p| p.strip_prefix(&home).unwrap().to_string_lossy().replace('\\', "/"));
        assert_eq!(of("C:\\Users\\me\\Pictures\\logo.png").as_deref(), Some("Logo.PNG"));
        assert_eq!(of("..\\xref\\walls\\grid.dwg").as_deref(), Some("xref/walls/grid.dwg"));
        assert_eq!(of("GRID.DWG").as_deref(), Some("xref/walls/grid.dwg"));
        assert_eq!(of("D:/nothing.jpg"), None);
        // a drawing is never meant by its own name: that would be a reference to itself
        assert_eq!(of("..\\plan.dwg"), None);
        enter("");
        assert_eq!(find("Logo.PNG"), None);
        let _ = std::fs::remove_dir_all(&home);
    }
}
