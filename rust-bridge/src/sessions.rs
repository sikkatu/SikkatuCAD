// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The open documents, and who waits for whom.
//!
//! One lock over the table of all sessions used to be held for as long as an operation ran. A picture of a 27 MB model
//! that an agent asked for took five seconds, and for five seconds every touch of the screen, on any other drawing too,
//! waited for it. Now there are three locks, and none of them is held while something is drawn or read:
//!
//! - **the table** (`SESSIONS`): only to find a session, to put one in or to take one out;
//! - **the facts** of a session ([`Facts`]): what the table and the question "has it changed?" (`status`) need to know.
//!   They can be asked while the document is being edited;
//! - **the session** itself ([`Session`]): an edit holds it from its beginning to its end, one after the other. Whoever
//!   only reads takes a copy of the document out of it ([`Doc`], two pointers) and lets it go. Such a copy never
//!   changes: an edit that comes meanwhile changes its own.
//!
//! The locks are taken in this order, and the table is never asked for by who holds one of the others.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use acadrust::document::CadDocument;

use crate::drawing::{Drawing, Shown};
use crate::edit::EditState;
use crate::ifc_doc::IfcDoc;
use crate::file_stamp;

/// What a session holds: a drawing (DWG/DXF through acadrust) or an IFC model. A clone is the document as it is now.
#[derive(Clone)]
pub(crate) enum Doc {
    Cad(Drawing),
    Ifc(Arc<IfcDoc>),
}

pub(crate) const NOT_A_DRAWING: &str = "not a drawing";

pub(crate) struct Session {
    pub doc: Doc,
    pub source_format: &'static str, // "dwg" | "dxf" | "ifc"
    /// Where it was opened from, and the file's (length, mtime ms) then: a changed file is opened afresh.
    pub path: String,
    pub stamp: (u64, u128),
    /// Phase 6: revision counter and undo/redo history of this session (`edit.rs`).
    pub edit: EditState,
    /// SHA-256 and size of the bytes the session was read from: the base of every edit made here (the passport of
    /// a saved file names it). `None` for a drawing made from nothing.
    pub source: Option<(String, u64)>,
}

impl Session {
    /// A document that has no file yet (`new_dxf`, `new_ifc`): unsaved until a `save` with a target.
    pub(crate) fn unsaved(doc: Doc) -> Session {
        let mut edit = EditState::default();
        edit.mark_unsaved();
        let source_format = if matches!(doc, Doc::Ifc(_)) { "ifc" } else { "dxf" };
        Session { doc, source_format, path: String::new(), stamp: (0, 0), edit, source: None }
    }

    /// The same document on its own, to try something on: what happens to it does not happen to this one.
    pub(crate) fn apart(&self) -> Session {
        Session {
            doc: self.doc.clone(),
            source_format: self.source_format,
            path: self.path.clone(),
            stamp: self.stamp,
            edit: self.edit.apart(),
            source: self.source.clone(),
        }
    }

    pub(crate) fn drawing_mut(&mut self) -> Result<&mut CadDocument, String> {
        match &mut self.doc {
            Doc::Cad(d) => Ok(d.change()),
            Doc::Ifc(_) => Err(NOT_A_DRAWING.to_string()),
        }
    }
}

/// What is known of a session without looking into its document.
#[derive(Clone, Default)]
pub(crate) struct Facts {
    /// Opened through the global API (`api_global`), not by the app's own screen.
    pub api: bool,
    /// Opened by a request that named a file (not by `open`): the oldest of these is dropped when the cap is hit.
    pub auto: bool,
    /// Held by the app's own screen: the drawing or the model the person has open. The API works in it like in any other
    /// session, but no request closes it, a new version of its file does not push it out, and it takes none of the places
    /// of [`crate::api_global::MAX_API_SESSIONS`]: only the app closes it (`cb_close`).
    pub screen: bool,
    /// Logical clock of the last use.
    pub used: u64,
    pub path: String,
    /// The file that its notes are kept beside, when that is not `path`: the app reads a drawing from a copy.
    pub notes_at: Option<String>,
    pub stamp: (u64, u128),
    pub source_sha256: Option<String>,
    /// The hash of the file that the edits of earlier sessions started from.
    pub first_sha256: Option<String>,
    pub rev: u64,
    pub unsaved: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl Facts {
    /// The file that the notes of this document are kept beside.
    pub fn beside(&self) -> &str {
        self.notes_at.as_deref().unwrap_or(&self.path)
    }

    /// The file among those that were written with it: what the app has opened may be a copy that lies alone.
    pub fn home(&self) -> &str {
        self.notes_at.as_deref().filter(|f| std::path::Path::new(f).is_file()).unwrap_or(&self.path)
    }

    fn read(&mut self, s: &Session) {
        self.path.clone_from(&s.path);
        self.stamp = s.stamp;
        self.source_sha256 = s.source.as_ref().map(|x| x.0.clone());
        self.first_sha256 = s.edit.first_sha256();
        self.rev = s.edit.rev;
        self.unsaved = s.edit.unsaved();
        self.can_undo = s.edit.can_undo();
        self.can_redo = s.edit.can_redo();
    }
}

/// One open document in the table.
pub(crate) struct Slot {
    pub id: u64,
    pub source_format: &'static str,
    facts: Mutex<Facts>,
    session: Mutex<Session>,
    /// The scene that the app's own screen was given last (see [`crate::drawing::Drawing::scene_since`]).
    pub shown: Mutex<Option<Shown>>,
    /// The loads of the house, once somebody asked for them (`loads.rs`).
    pub loads: Mutex<Option<crate::beside::Held<crate::loads::Loads>>>,
    /// The results of its calculation, the same way (`results.rs`).
    pub results: Mutex<Option<crate::beside::Held<crate::results::Results>>>,
}

/// A panic inside an operation is caught where it is called from and leaves the document as it was (`edit::guarded`), so
/// a lock that it passed through is as good as before.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Slot {
    pub(crate) fn new(session: Session, mut facts: Facts) -> Slot {
        facts.read(&session);
        facts.used = tick();
        Slot { id: next_session_id(), source_format: session.source_format, facts: Mutex::new(facts), session: Mutex::new(session), shown: Mutex::new(None), loads: Mutex::new(None), results: Mutex::new(None) }
    }

    pub(crate) fn facts(&self) -> Facts {
        lock(&self.facts).clone()
    }

    pub(crate) fn note<R>(&self, f: impl FnOnce(&mut Facts) -> R) -> R {
        f(&mut lock(&self.facts))
    }

    /// The document as it is now, and the number of this state. Waits for an edit that is under way.
    pub(crate) fn doc(&self) -> (Doc, u64) {
        crate::around::enter(self.facts().beside());
        let s = lock(&self.session);
        (s.doc.clone(), s.edit.rev)
    }

    /// Looks into the session, briefly.
    pub(crate) fn look<R>(&self, f: impl FnOnce(&Session) -> R) -> R {
        f(&lock(&self.session))
    }

    /// Runs what changes the session; one at a time.
    pub(crate) fn change<R>(&self, f: impl FnOnce(&mut Session) -> R) -> R {
        crate::around::enter(self.facts().beside());
        let mut s = lock(&self.session);
        let rev = s.edit.rev;
        let out = f(&mut s);
        self.note(|facts| {
            facts.read(&s);
            if facts.rev != rev {
                facts.auto = false; // an edited session is kept until it is closed: the edits exist only here
            }
        });
        out
    }

    /// С4.5: the file that the session was read from is not as it was when it was read (another program wrote it).
    /// Only the length and the time are compared, so this says "look at it", not "it differs": the caller compares
    /// `source_sha256` with the hash of the file. A save over the source brings `stamp` along and never counts; a drawing
    /// made from nothing has no file to watch.
    pub(crate) fn disk_changed(facts: &Facts) -> bool {
        if facts.path.is_empty() {
            return false;
        }
        let now = file_stamp(&facts.path);
        now != (0, 0) && now != facts.stamp
    }
}

pub(crate) type Table = HashMap<u64, Arc<Slot>>;

static SESSIONS: Mutex<Option<Table>> = Mutex::new(None);
static NEXT_ID: Mutex<u64> = Mutex::new(1);
static CLOCK: Mutex<u64> = Mutex::new(0);

pub(crate) fn tick() -> u64 {
    let mut c = lock(&CLOCK);
    *c += 1;
    *c
}

/// A new session number (never given twice in one process).
fn next_session_id() -> u64 {
    let mut next = lock(&NEXT_ID);
    let id = *next;
    *next += 1;
    id
}

/// The table, for a moment: nothing that takes long may run in `f`.
pub(crate) fn with_table<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    f(lock(&SESSIONS).get_or_insert_with(HashMap::new))
}

pub(crate) fn put_in(slot: Slot) -> Arc<Slot> {
    let slot = Arc::new(slot);
    with_table(|m| m.insert(slot.id, Arc::clone(&slot)));
    slot
}

pub(crate) fn find(id: u64) -> Option<Arc<Slot>> {
    with_table(|m| m.get(&id).cloned())
}

/// Takes a session out of the table. What still works in it goes on to its end and then lets the document go.
pub(crate) fn close(id: u64) {
    let gone = with_table(|m| m.remove(&id));
    drop(gone); // a large document takes a while to be freed: not under the lock
}

/// Files are written one at a time: two writers of one file would use the same `.partial`.
pub(crate) static WRITING: Mutex<()> = Mutex::new(());

/// The notes beside a model are read, changed and written again: one request at a time.
pub(crate) static NOTES: Mutex<()> = Mutex::new(());
