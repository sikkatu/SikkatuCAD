# Changelog

Everything listed under a version is new since the version below it. The short texts that F-Droid shows live in
`fastlane/metadata/android/<locale>/changelogs/<versionCode>.txt`; this file is the full list.

## 1.3.0

### Drawings (DXF / DWG)

- **New drawing tools**: smart pen (a freehand stroke becomes a line, circle, rectangle or polyline), circle by two or
  three points, arc by three points, leader with a note, insert a block, and "Make block" from the selected object.
- **Layer for new objects** is chosen in the draw panel.
- **Selected object**: its panel shows length, perimeter or area; any object (text, block, dimension, hatch included) is
  outlined when you tap it.
- **Hatches** are drawn with their fill and pattern lines; **tables** are drawn with grid lines and cell text;
  **dimensions** without their own block are drawn from the dimension style, with arrows and numbers, and new
  dimensions get a style that is readable at the size of the drawing.
- **Measuring** (distance, angle, area) snaps to end points, midpoints, centres, nodes, intersections and the nearest
  point, and the kind of the snap is named on the screen. The mode can be stopped (Stop, Undo point, Clear; "Back" leaves it).
- **Selection and snapping now run in the Rust core**, so the app and the agents get the same answers.
- **A file replaced by another program while it is open**: with no edits of yours it is read again quietly; with edits a
  bar asks "Open new version" or "Keep mine".

### IFC models

- **Doors, windows and openings**: slide along the wall, change the size of an opening, shift a wall across its axis
  together with its openings and fillings. The result is checked and every edit can be undone.
- **Highlight and isolate** in the 3D viewer: the elements another program asked to show are painted and the rest
  dimmed, or only they are kept; the button "Whole" returns the whole model.
- A warning is shown before editing an element that is marked as locked.

### Exchange with other programs

- **Inbox** (Settings, and a small button with a number in the header while something is new): the folders that
  programs and agents leave for the app, newest first, with *new*, *updated* and *asked to show* marks.
- A file of a folder is opened **where it lies**, not as a copy. **Save** writes `NAME.edited.EXT` next to it with an
  **edit passport** `NAME.edited.json` (what was changed, step by step; the journal continues across sessions). The
  source file is not touched.
- **Show in model**: from a drawing element with a GlobalId to the same element in the IFC model of the same folder.
- A program can ask the app to **show** an element; the app opens the file and selects it (in 3D also highlights or
  isolates). Requests made while the app is in the background wait and are marked in the Inbox.
- A folder is removed 30 days after its newest file (files left loose in the exchange directory still go after one day).

### Local API and library

- Folder names (`FOLDER/NAME`), file hashes, `GET /files?folder=`, the edit passport on `save`, and `show`.
- New operations: `blocks`, `measure`, `snap_at`, `measure_points`, `pick_at` with the shape of the object; new entity
  types `LEADER` and `INSERT`; the edit actions `make_block`, `slide`, `resize_opening` and `move_normal`; `status` tells
  the hash of the source and whether the file under the session changed.
- `view` (the picture for agents) draws hatches, tables and text with a vector font (DejaVu Sans, subset).
- The Rust core `cadbridge` builds as a library without JNI.
- Details: [docs/API.md](docs/API.md).

### Known limits

- `highlight` and `isolate` act in the 3D viewer only; a drawing ignores them (`select` works).
- The 3D viewer works on a copy and does not watch the file on disk.
- Sliding a door or window or resizing an opening changes sizes and attributes only; a composite body of a window is not
  rebuilt, and resizing an opening whose profile is an arbitrary closed profile is refused.
- Text alignment (TEXT / MTEXT) is not applied in `view`: the text starts at the insertion point.
- A block is made from one selected object; raster images cannot be inserted.

## 1.2.0

- Edit drawings on the tablet; draw with a finger (the shape follows the finger, exact sizes in the **Numbers** card).
- A new drawing is a real `.dxf` file in `Drawings/`, saved by itself as you draw.
- IFC models can be edited on the device too (walls, slabs, columns, doors, windows).
- An icon and a tooltip on every button; the README is readable in the app.
- Agents can edit through the local API.

Earlier versions: see the tags and the commit history.
