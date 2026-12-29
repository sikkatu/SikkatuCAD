<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: 2026 Sikkatu -->

# SikkatuCAD API for agents

A program on the same phone (an AI agent in Termux or PRoot, a script, `adb`) can use the CAD functions of the
app without a screen: open an IFC model or a DWG/DXF drawing, search it, measure it, render a picture of it.
Everything is **off until you switch it on** in the app (Settings → API for agents), nothing leaves the phone,
and every call needs a **token**.

There is one set of operations (`op`). Three thin transports carry them:

| Transport | Use it for | Needs |
|---|---|---|
| **A. `cadtool`** command line | a PC, or PRoot on the phone, working on a file directly | nothing from the app |
| **B. Intent** (`am broadcast`) | `adb`, Termux | Intent switch on, token |
| **C. HTTP** on `127.0.0.1:8765` | agents; the only one that can upload files | HTTP switch on, token |

All three give the same answers, because the reading and checking code is the same code the app uses.

---

## 1. Request and reply

A request is one JSON object with an `"op"`:

```json
{"op": "find", "file": "FZK-Haus.ifc", "selector": "IfcWall", "limit": 5}
```

A reply is one JSON object:

```json
{"ok": true,  "data": { ... }, "bytes": 1234}
{"ok": false, "error": {"code": "not_found", "msg": "no such file: FZK-Haus.ifc"}}
```

**Size and pages (stage C18.5).** `bytes` is the size of `data` as sent. A reply to HTTP or Intent larger than
256 KB (`max_reply_bytes` in the request changes the limit, `0` lifts it; cadtool has none) is cut: the largest list
of the reply (`elements` of `scene`, `items` of `find`, ...) keeps what fits, `truncated: true` and `shown` say so,
and `next` is the request for the rest (the same request with `page_field` and `page_offset`). Pages come in the
order of the whole list. A reply with no list to cut comes whole, with `over_limit: true`. Measured `scene`:
FZK-Haus 39 KB, Duplex MEP 392 KB, Clinic HVAC 1.6 MB.

**Lengths as text (stage C18.6).** In a request of an IFC model every length (`at`, `start`, `end`, `width`,
`height`, `thickness`, `size`, `path`, `dx`, `elevation`, `clearance` ...) is a number of metres or a text with its
unit: `"1800 мм"`, `"180 cm"`, `"1,8 м"`, `"1.8m"`, `"1800mm"`, `"2 ft"`. A text that starts like a number but is no
length is refused with `reason: param_not_length` and the key in `param`. Replies are always in metres; angles and
names are never read as lengths.

### Which file or session

* `"file": "NAME"` or `"file": "FOLDER/NAME"`: a file name in the **API directory** (see §5; a folder is one level
  down, see *Exchange folders*). The first request that names a file
  opens it; the next ones reuse it. At most **4** files stay open; the least recently used one that was opened
  this way is closed to make room. A file that changed on disk is opened again; a session of the earlier version that
  holds unsaved edits stays open under its number beside the new one. A session that a request works with is never
  closed to make room (stage C23), so requests in parallel threads do not lose the session that was opened for them,
  however many files they name.
* Requests in parallel threads do not wait for each other. One that reads (a picture, a check, a save) works on the
  document as it was when the request came: edits made meanwhile are not in its answer. The edits of one session are made
  one after the other.
* `"session": N`: a session made by `{"op":"open","file":"NAME"}`. Sessions made by `open` are never closed
  behind your back; close them with `{"op":"close","session":N}` (or `{"op":"close_all"}`).
* What the person has open **on the screen of the app** is a session too, with `screen: true` in `sessions`. A request
  that names its file or its number works in it, and the person sees the edit. It takes none of the 4 places, a new
  version of its file does not end it, and no request closes it: that is up to the person.
* `"path": "/absolute/path"`: only the **Intent** transport accepts it (and only a path the app is allowed to
  read). HTTP refuses it: upload the file instead.

### Error codes

| `code` | HTTP | Meaning |
|---|---|---|
| `bad_args` | 400 | missing or wrong parameter, unknown `op`, bad selector, a name that is not `NAME` or `FOLDER/NAME` |
| `forbidden` | 403 | an operation that only the app's own screen may call (`show_pending`, `show_take`, `ui_state`) came over a transport for agents |
| `unauthorized` | 401 | no or wrong token |
| `disabled` | 403 | the transport is switched off in the app |
| `no_session` | 404 | no `session` and no `file` in the request, or the session does not exist |
| `not_found` | 404 | no such file, no such element, nothing matches, nothing to undo or redo |
| `not_supported_for_format` | 422 | the operation does not apply to this kind of file or element (for example `tree` on a drawing, `delete` of a storey, `add_wall`); a DWG older than R10 |
| `model_broken` | 422 | the file cannot be read, or its geometry is damaged; `msg` says so when a drawing is damaged, was not downloaded completely or asks for a password |
| `edit_failed` | 422 | an edit was refused (`edit_batch`: `error.index` is the number of the edit in the list), or `validate` found a new error and the change was undone |
| `lossy_save` | 422 | the file written would lose solid bodies (3DSOLID, REGION, BODY) or, in a DWG, any objects; nothing was written (see `allow_loss`) |
| `save_mismatch` | 500 | the IFC file that was written does not read back the same (a class count or a GlobalId differs); the file stays as `NAME.partial` |
| `io` | 500 | reading or writing a file failed |
| `internal` | 500 | a bug; the message tells where |

Other 4xx/5xx codes (405, 409, 411, 413, 503) come from the HTTP server itself and carry the same JSON error.

### Refusals that say what would work (stage C18.1)

Many refusals carry more than `code` and `msg`; the codes and HTTP statuses above do not change:

```json
{"ok": false, "error": {"code": "edit_failed", "reason": "opening_out_of_wall", "param": "at",
  "msg": "the opening at 4.80 m would span 4.35..5.25 m along the wall, the wall is 5.00 m long; the nearest place is at 4.55 m",
  "details": {"wall_length": 5.0, "span": [4.35, 5.25], "nearest_at": 4.55},
  "fix": [{"op": "edit", "action": "add_door", "target": "2O2Fr$t4X7Zf8NOew3FLKI", "params": {"at": 4.55, "width": 0.9, "height": 2.1}}]}}
```

* `reason`: the exact cause, one of the table below. Take decisions on `reason`, not on the words of `msg`.
* `param`: the parameter of the request at fault (a key of `params`, or `target`, `path`, `allow_empty` ...).
* `fix`: at most three requests that work as they are (add `session`); the first is the nearest to what was asked.
* `details`: the numbers behind the refusal, in metres.
* `msg` says it with numbers. The app shows it in its own language (`CoreMessages.kt` has a rule for every message a
  person can reach from a screen).

| `reason` | `code` | When | `param` | `details` | `fix` |
|---|---|---|---|---|---|
| `opening_out_of_wall` | `edit_failed` | a new door, window or opening (`add_door`, `add_window`, `add_opening`) would stick out of the wall along its axis, or `slide` / `resize_opening` would move it out | `at` or `width` | `wall_length`, `span` (from the start of the wall), `nearest_at` | the same edit at `nearest_at`; for a too wide one a narrower one |
| `wall_too_low` | `edit_failed` | the top of the new opening (`sill` + `height`) is above the top of the wall somewhere over its width (the top of the wall is the upper outline of its body, so a gable wall counts at every point); `resize_opening` above the wall | `height` | `short_by`, `max_height`, `wall_height_here`, `nearest_at` (`null` when no place along the wall is high enough) | the same edit at `nearest_at`, and with `height` = `max_height` |
| `opening_overlap` | `edit_failed` | the new opening (or a moved one) overlaps another opening of the same wall | `at` | `other`, `other_span`, `nearest_at` | the same edit at `nearest_at` |
| `target_not_found` | `not_found` | no element has the GlobalId | — | `guid` | `find` of the elements |
| `not_a_guid` | `bad_args` | the text is not a GlobalId | — | — | — |
| `not_a_line_circle` | `bad_args` | `make_circles`: the object is no piece of a circle or an arc made of straight pieces, or the block or the drawing has none | `handles`, `block` or `all` | — | — |
| `nothing_there` | `bad_args` | a tool for drawings found no line at the point, nothing to stretch in the frame, or no text with the words | — | — | — |
| `not_a_line`, `inside_block`, `layer_locked`, `closed`, `spline_end`, `inside_polyline` | `bad_args` | what is at the point cannot be taken by this tool: it is no line, a part of a block, on a locked layer, closed (`extend`), the end of a spline, or a corner in the middle of a polyline | — | — | — |
| `nothing_to_meet` | `bad_args` | `extend`: no other object lies ahead of the line | — | — | — |
| `no_corner`, `not_straight`, `too_big` | `bad_args` | `fillet`, `chamfer`: the two do not meet in a corner, a straight cut of an arc, or the lines are too short; `most` is the largest radius that two straight lines take | — | `most` | — |
| `too_far`, `no_side` | `bad_args` | `offset`: nothing is left of the line at this distance, or the point lies on the line | — | — | — |
| `ends_apart` | `bad_args` | `join`: no two of the objects have a common end | — | — | — |
| `one_target` | `bad_args` | `targets` with an action that takes one `target` | `targets` | — | — |
| `no_rebar_here` | `not_found` | `site`, `site_answer`, `site_report`: the element has no bars in the model | `guid` | — | — |
| `nothing_to_print` | `bad_args` | `plot`, `save_as_pdf`, `site_report`: the drawing, the area, the sheet or the model has nothing that comes out on paper | — | — | — |
| `no_such_paper`, `no_such_layout`, `too_many_pages` | `bad_args`, `not_found` | `plot`, `save_as_pdf`: a paper that is not known (or a side of it is not 50 to 5000 mm), a layout that the drawing does not have, a scale that takes more than 400 pages | `paper`, `sheets` | — | — |
| `bad_point`, `bad_date`, `no_such_value`, `not_a_picture`, `not_a_sound`, `too_large`, `too_many` | `bad_args` | `add_note`, `edit_note`: a place or a shape without two numbers for each point, a day that is not written `2026-12-30`, a word that is not one of a list, a photograph that is no JPEG and no PNG, a recording of an unknown kind, a file of more than 60 MB, more than 20 000 pieces drawn at one note | its name | — | — |
| `param_missing` | `bad_args` | a required parameter is missing | its name | — | — |
| `param_not_number` | `bad_args` | a parameter that takes a number got something else | its name | — | — |
| `param_not_positive` | `bad_args` | a size is zero or negative | its name | — | — |
| `port_taken` | `bad_args` | `connect` or an end of `add_run` names a port that is connected already | `to`, `from` or `to` of the run | `port`, `connected_to` | `connect` with `replace: true`; `disconnect` of the port |
| `run_u_turn` | `bad_args` | the path of `add_run` turns back on itself (more than 175°) | `path` | `point` (index), `at`, `turn_degrees`, `max_turn_degrees` | — |
| `run_points` | `bad_args` | the path of `add_run` has fewer than two points apart, or a negative `bend_radius` | `path` | — | — |
| `format_read_only` | `not_supported_for_format` | creating ports, systems or the new shapes in an IFC2X3 model | — | — | `new_ifc` |
| `model_wipe` | `edit_failed` | the edit would leave the model without elements or without storeys (C18.3) | `allow_empty` | `elements_before`, `storeys_before`, `elements_after`, `storeys_after` | — |
| `bad_request_id` | `bad_args` | `request_id` is not a text of 1..200 characters | `request_id` | — | — |
| `system_mismatch` | `bad_args` | `connect` or an end of `add_run` joins ports of two different systems | `to`, `from` | `ports`, `kinds`, `flows`, `systems` | — |
| `port_kind_mismatch` | `bad_args` | a pipe port to a duct port, or two ports that both give (`SOURCE`) or both take (`SINK`) | `to`, `from` | as above | — |
| `run_follow_failed` | `edit_failed` | a move with `drag_runs` would leave a joint more than 5 mm open | — | `ports`, `gap` | — |
| `run_too_short` | `edit_failed` | a move with `drag_runs` would turn a segment inside out | — | `segment`, `length` | — |
| `tee_too_close_to_end` | `edit_failed` | `split_run` nearer to an end of the segment than the leg of the tee | `along` | `along`, `segment_length`, `leg`, `end_port`, `end_port_free` | — |
| `not_a_segment` | `not_supported_for_format` | `split_run` on something that is not a straight segment with two ports | `target` | — | — |
| `size_unknown` | `not_supported_for_format` | the size of a segment cannot be read (no sizes in `SKT_Mep` or on its ports) | — | — | — |
| `branch_along_run` | `bad_args` | `branch_dir` of `split_run` runs along the segment | `branch_dir` | — | — |
| `no_route` | `edit_failed` | `find_route`, `add_run` without a `path`: something stands in every way, a drain has too little height, the bends have no room, or no way was found | — | `why` (`closed`, `height`, `no_room`, `not_found`), `blocked_by` or `fall`, `needed` | — |
| `no_free_port` | `bad_args` | `find_route`: the element has no free port of the kind of the run | `from_element`, `to_element` | — | — |
| `needs_place` | `bad_args` | `sun`: the model does not say where the building stands | `lat` | — | — |
| `not_a_pdf`, `pdf_locked`, `no_such_page`, `page_not_whole`, `pdf_page_is_picture`, `pdf_page_too_large`, `bad_scale` | `bad_args` | `pdf_pages`, `new_dxf {pdf}`: the file is no PDF, has a password, has no such page, the page has only a picture on it or too many lines, the scale is no number above 0 | `page`, `scale` | — | — |
| `no_walls_found`, `too_many_lines` | `bad_args` | `find_walls`: no two parallel lines at the distance of a wall on these layers; more lines than it takes | `layers`, `hidden_layers` | — | — |
| `no_walls_for_plan` | `bad_args` | `plan_sheet`: no storey has walls | `storey` | — | — |
| `nothing_for_sheets`, `sheet_too_small` | `bad_args` | `sheet_set`: the model has neither a storey with walls nor bars; the plan, a table or an element does not go on the paper that was asked for | `paper`, `scale`, `steel_scale` | — | — |
| `sikkatu_draws_itself` | `not_supported_for_format` | `sheet_set {what: ["steel"]}` of a house of SIKKATU, which draws its bars itself | `ready` | — | — |
| `same_mark` | `bad_args` | `sheet_set`: two sections were given one mark in `stamp.marks` | `marks` | — | — |
| `sheet_no_frame` | `bad_args` | `sheet_set {ready}`: the drawing has no frame of a paper of the standard | `ready` | — | — |
| `no_sheets_beside` | `not_found` | `sheet_set {ready: "beside"}`: no drawing lies with the model whose name begins with a letter and a number | `ready` | — | — |
| `sheet_no_memory` | `bad_args` | `sheet_set {old}`: another program has saved this sheet without the record of what it was made from | `old` | — | — |
| `embed_not_here`, `embed_no_face`, `embed_no_room` | `not_supported_for_format`, `bad_args` | `add_embed`: this is no concrete that is cast on the site; other concrete covers the face there; the plate or its anchors have no room on the face | `at` | `wide`, `high`, `edge` (mm) | with `exact` the same edit at the nearest place |
| `concrete_thin`, `anchor_short`, `anchors_close`, `plate_thin` | `bad_args` | `add_embed`: too little concrete behind the face; an anchor shorter than it has to be; anchors or bolts too near to one another; a plate too thin for its anchors | `d`, `length`, `plate`, `spacing` | `has`, `needs` (mm) | `concrete_thin`: the same edit with the thickest anchors that go |
| `stamp_no_attributes`, `stamp_size`, `too_many_people` | `bad_args` | `sheet_set`, `stamp_about`: the drawing has no attributes; it is not a title block alone in millimetres; more people than the form has rows | `stamp_file`, `people` | — | — |
| `loads_cases_apart`, `results_cases_apart` | `bad_args` | the factors take two cases of which one stands in the place of the other | `loads`, `results` | `cases` | — |
| `request_id_reused` | `bad_args` | the `request_id` was used in this session for another request (C18.4) | `request_id` | — | — |

A refusal inside `edit_batch` keeps its `reason`, `param`, `details` and `fix`, and has `index`, the number of the
edit in the list; its `msg` starts with the code of the inner refusal (`"not_found: no entity with guid ..."`). In a
batch with `atomic: false` each failed entry of `results` has the same `error` object.

---

## 2. Operations

`IFC` = IFC model, `DWG` = DWG or DXF drawing.

### Session

| `op` | Parameters | Reply (`data`) | IFC | DWG |
|---|---|---|---|---|
| `health` | | `{api, version, build, sessions, max_sessions}`; `sessions`: how many of the places are taken; `build`: which build of that version the app is, `v1.5.0` for the release, `v1.5.0 + 2 · f3e3c2d` two commits after it (null where the core runs without the app) | yes | yes |
| `ping` | `session` or `file` | `{pong: true, session}`: the session is there (opens the file when it is named) | yes | yes |
| `palette_add` | `file` | C13.3, no session: the ready elements of a palette file of one's own join the palette (`palette.user.json`); see *Elements of any class* | yes | – |
| `run_directions` | `from`, `dir?`, `first?`, `system?`, `ray: {origin, dir}`, `min_length?`, `prev?`, `px_per_degree?` | C12.8, no session: where the next piece of a run goes for a touch (see *Networks*) | yes | – |
| `show` | `file` (`FOLDER/NAME`), `select?`, `highlight?`, `isolate?`, `color_by?` with `scale?`, `values?`, `no_value?` | С4.4, for an outside program: asks the app to open a file of the API directory and show elements in it (see *Exchange with the app*) | yes | yes |
| `show_pending`, `show_take`, `ui_state` | `show_take {file?, foreground?}`, `ui_state {foreground?, build?}` | the app's own side of the `show` queue: what waits, taking it, whether the screen is in front. Over a transport for agents: `403 forbidden` | yes | yes |
| `guide` | | `{format: "markdown", text, reference}`: how an agent works with this API, the text of [AGENT.md](AGENT.md); needs no file and no session | yes | yes |
| `open` | `file` | `{session, format, file, auto, screen, rev, unsaved, reused}` | yes | yes |
| `sessions` | | `{sessions: [{session, format, file, auto, screen, rev, unsaved}]}` | yes | yes |
| `new_dxf` | `units` (`mm` by default; `cm`, `m`, `in`, `ft`, `unitless` ...), `template?` (`house_sketch`), or `pdf` (a page of a PDF, see *A page of a PDF*) | `{session, format: "dxf", rev: 0, unsaved: true}`: a drawing from nothing, save it with `save_as_dxf` or `save_as_dwg`. `template: "house_sketch"` (stage C25) makes the house sketch for Sikkatu: millimetres, the layers of *House sketch* below with their colours, the application `SKT` and a snap and grid of 100 mm; another template is `bad_args` | no | yes |
| `pdf_pages` | `file` (or `path`) | `{count, pages: [{page, size_mm, lines, fills, texts, pictures, patterns, scales: [{scale, said}]}]}`: what stands on the pages of a PDF and the scales that they name, the likeliest first; needs no session | yes | yes |
| `sheets_pdf` | `drawings` (a list), `path` (or `file`), `title?`, `author?`, `date?`, `map?` | the sheets of a set as one PDF, each on its own paper and in black: the reply of `save_as_pdf`; needs no session. Where a sheet sends the reader to another one, the PDF has a link; `links` counts them, and with `map: true` the reply has the map of `sheet_links`. Writes a file | yes | yes |
| `sheet_links` | `drawings` (a list: `{"path"}` or names), `guid?` | where the sheets of a set lead, in millimetres of the paper from its lower left corner: `{sheets: [{file, size, links: [{box, to, text, there}]}], shows: {GUID: [i, ...]}}`; `to` and `i` are places in the list, `there` the box of the title that is meant on the other sheet, or null. With `guid`: `{guid, sheets: [{sheet, file, size, boxes}]}`, the sheets that show this element of the model and where. Needs no session. See *Links of the sheets* | no | — |
| `sheet_at` | `path` (or `file`), `at` `[x, y]`, `reach?` (2) | the elements of the model that a place of a sheet shows, millimetres of the paper from its lower left corner: `{file, guids, text?}`; first the words there, then the nearest line within `reach`, then the smallest thing that the place lies in. Needs no session | no | — |
| `new_ifc` | `name?`, `units?` (`m` by default, or `mm`), `storeys?` (`[{name, elevation}]`, metres; one storey at 0 by default) | `{session, format: "ifc", schema: "IFC4", storeys: [GlobalIds], rev: 0, unsaved: true}`: an IFC4 model from nothing (project, units, the Body and Axis contexts, site, building, storeys); save it with `save` and a `path` or a `file` | yes | no |
| `palette` | `lang?` (`en`, `ru`, `zh`, `es`, `th`; `es` is the Spanish of Mexico, stage C31) | the ready elements by section, with their forms: see *Elements of any class* below; needs no file | yes | yes |
| `classes` | `schema?` (`IFC4` by default, `IFC4X3`, `IFC2X3`), `root?` (`IfcElement`), `q?` (part of the name) | `{schema, root, total, classes: [{class, group, predefined_types, type_class}]}`: the classes `add_element` can make; needs no file | yes | yes |
| `status` | `session` | `{session, format, rev, unsaved, can_undo, can_redo, source_sha256, disk_changed}`: the cheap poll (does not read the document). `source_sha256` is the hash of the file as the session read it (null for a drawing made from nothing); `disk_changed` says that the length or the time of that file is not what it was when it was read, so it may be another file: compare `source_sha256` with the hash of the file. A save over the source is not a change | yes | yes |
| `share` | `session` | `{session, shared: true, rev}`: makes a session that the app opened for its own screen visible to the API (`sessions`) | yes | yes |
| `close` | `session` | `{closed}`; a session of the app's screen stays open: `{closed: null, kept, screen: true}` | yes | yes |
| `close_all` | | `{closed: [ids], kept: [ids]}`: `kept` are those of the app's screen, and for the token that only reads those with unsaved edits | yes | yes |
| `info` | | what is in the file (IFC: schema, classes, storeys, unit; drawing: units, layers, entity classes, bounds, warnings) | yes | yes |
| `save` | see below | writes the file in its own format | yes | yes (DXF as DXF, DWG as DWG) |
| `save_as_dxf` | see below | writes a DXF | no | yes |
| `save_as_dwg` | see below | writes a DWG of the version of the drawing; a drawing of R12 or older becomes a DWG of AutoCAD 2000 (`note` says so) | no | yes |
| `save_as_pdf` | `path` (or `file` together with `session`) and what `plot` takes, `notes?`, `title?`, `author?`, `date?`, `words?` | the drawing as a PDF, at a scale that a ruler agrees with, see *On paper* | no | yes |
| `plot` | see *On paper* | which pages `save_as_pdf` would write, without writing anything | no | yes |

**Save rules.**

* A save needs a **target**: `"file": "NAME"` together with `"session": N` (a request without `session` uses
  `file` as the *input*), or `"path": "/absolute/name"` (cadtool and Intent only), or `"overwrite": true`
  to write over the file the session was opened from. Without any of them the answer is `bad_args`: nothing is
  ever written over the source by accident.
* A target that is the source file needs `"overwrite": true`.
* The file is written to `NAME.partial`, checked, and only then renamed to `NAME`. The folder of a
  `"file": "FOLDER/NAME"` is made when it is not there; a folder of a `"path"` is not.
* **IFC:** the written file is read again; the number of entities of every class and the set of GlobalIds
  must be those of the model, otherwise `save_mismatch` and the `.partial` file stays for inspection.
  The reply has `entities_before`, `entities_after`, `guids`, `lost`.
* **Drawings:** a DWG is always read back and its objects counted, a DXF when the drawing holds solid bodies
  (`acis_check`); fewer objects or bodies than before is `lossy_save` unless the request has `"allow_loss": true`.
  `warnings` lists the objects of other programs that the format cannot hold. DXF and DWG of version R2000 and
  older keep no true colour: `set_color` with `rgb` is saved as the nearest ACI colour.
* The reply has `saved` (the path written), `bytes`, `overwrote_source`, `unsaved`. A save over the source file, or
  of a session that has no source file (`new_dxf`, `new_ifc`), saves the session: `unsaved: false`. A save of a
  session opened from a file to another name is a copy (1.3.5): `copy: true`, and `unsaved` stays as it was — the
  source file has not got the edits, so an agent that closes on `unsaved: false` does not lose them.
* **Translated copy.** With `"texts": [{"id", "text"}, ...]` (the ids of `extract_texts`) a save writes the file with
  these words, and the open document keeps its own: its history, its `rev` and what is unsaved do not change. The reply
  has `copy: true` and `texts: {applied, unchanged, unknown, failed}`. Such a copy goes to another file than the source
  and has no passport, else `bad_args`.
* **Passport.** `"passport": true` (IFC and drawings) writes the passport of the edit next to the saved file
  (`model.edited.ifc` gives `model.edited.json`: written to a temporary file and renamed, every save writes it
  again) and returns it as `passport`, with the path as `passport_file`. `"app_version"` (optional) is the version
  the passport names; `app.build` is there when the core runs in the app. The saved file itself is already in place when the passport fails: the answer is then `io`
  and says so.

```json
{"format": "sikkatucad-edit", "version": 1,
 "source": {"name": "model.ifc", "sha256": "…", "bytes": 1234567},
 "saved":  {"name": "model.edited.ifc", "sha256": "…", "bytes": 1240000, "at": "2026-12-08T12:34:56Z"},
 "app":    {"name": "SikkatuCAD", "version": "1.5.0", "build": "v1.5.0 + 2 · f3e3c2d"},
 "sessions": 1,
 "journal": [{"rev": 1, "session": 1, "action": "move", "target": "<GlobalId or handle>", "params": {"dx": 0, "dy": 0.6}, "at": "…"}]}
```

  `source` is the file the session was **opened from**, as it was when it was read (a file replaced on disk since
  does not change it); a session made by `new_dxf` has no `source` (`null`). `journal` holds the edits in force, in
  order; a batch gives several records with one `rev`; `undo` takes its records out and `redo` brings them back (so
  the numbers grow from record to record, but some may be missing).
  It is kept apart from the undo history, so the 20-step limit does not cut it; it holds at most 10 000 records
  (the oldest go, and `journal_dropped` says how many). Units are those of `edit`: metres for IFC, drawing units
  for DXF and DWG.

  **The chain.** When a session opens a file that has a passport next to it (`model.edited.ifc` and
  `model.edited.json`) and `saved.sha256` of that passport equals the sha-256 of the bytes just read, the chain goes
  on: `source` stays what the first edit started from, `previous` (a copy of the old `saved`) is the file this
  session started from, `journal` is the earlier records followed by this session's, every record with the `session`
  that made it (records of a passport without `session` count as session 1), and `sessions` is the number of sessions
  so far. An `undo` takes back only this session's edits. The cap of 10 000 records is for the whole chain, and
  `journal_dropped` adds up. A passport that is damaged, of another `format` or `version`, or that does not describe the
  file as it is now (someone replaced it) is not used: the chain starts again from that file, `sessions` is 1 and
  there is no `previous`. Opening the original `model.ifc` again starts a new chain too: only a file opened with its own
  matching passport continues one.

### Read

| `op` | Parameters | Reply | IFC | DWG |
|---|---|---|---|---|
| `scene` | `layout?` (a drawing: the name of a paper layout, stage C30) | the flat list of drawable elements; with `layout` the sheet (see *Paper sheets* below), plus `layout` and `paper_handles`. Of a drawing: what is invisible in the file is not in the list; the values of attributes are texts of the type `ATTRIB`; everything of a block reference, a dimension or a table on a frozen layer has that layer in `l`; `unsupported` counts by type what cannot be drawn (`SHAPE`, `OLE2FRAME`; `IMAGE`, `UNDERLAY` and `XREF` when the file they refer to is not there), see *What a drawing refers to* | yes | yes |
| `tree` | | spatial tree: project, site, building, storeys, elements | yes | no |
| `notes` | `status?` | C19: the notes of the model (BCF 2.1, `NAME.bcf` beside the model file): `{notes, total, file}` | yes | no |
| `standard_sets` | `guid` | C13: the property sets of the IFC standard that apply to the element: `{guid, edition, sets}` | yes | no |
| `wall_elevations` | `walls?`, `storey?`, `all?`, `lang?` | C16: each wall seen from its right, with its openings, sleeves and runs, in millimetres: `{walls, total, units: "mm"}` | yes | no |
| `wall_sheets` | the same, and `lang?` (`en`, `es`, `ru`, `th`, `zh`) | C16: the elevations of the walls with openings as one DXF sheet for the factory: `{text, marks, ...}` (see *Walls*); no wall with an opening: `nothing_to_draw` | yes | no |
| `plan_sheet` | `storey?` (GlobalId or name), `height?` (of the cut over the floor, 1.2 m), `scale?` (100), `lang?` (`en`, `es`, `ru`, `th`, `zh`), `title?` | the plan of a storey, or of each one with walls, as a DXF sheet (AC1027, millimetres): cut walls, doors with their way, windows, stairs, axes, three rows of dimensions, marks of the openings (the `Tag` of a window or a door when that is letters and a number, otherwise a number by the size that no `Tag` has), names and areas of the rooms, and the table of the openings. Its layers are those of the sheets of SIKKATU: `WALL`, `HATCH-CUT`, `COL`, `DOOR`, `WINDOW`, `STAIR`, `FLOOR`, `FURN`, `AXIS`, `DIM`, `TEXT`, `ROOM`, `TABLE`, `TITLE`; dimensions have the style `SKT_DIM`, texts `SKT`. The fill of each cut wall and column, doors, windows, what is seen below the cut and the words of a room carry XDATA `SKT` with `guid:<GlobalId>`: `{format: "dxf", text, sheets, scale, height, storeys: [{name, level, turned, axes, openings, paper_mm, rooms}], marks: [{mark, kind, width, height, sill, count}]}` | yes | no |
| `sheet_set` | see *Sheets of a set* | the plans of the storeys and the schedules of the reinforcement as numbered sheets with frames and title blocks, the general data first; or, with `old`, those of the time before brought up to date | yes | no |
| `sheet_check` | | what is wrong with a sheet that is open: `{sheet, paper, scale, no, total, name, own, problems: [{code, at?, text?, other?, graph?, guid?, sheet?, h?}]}`, see *Sheets of a set* | no | yes |
| `stamp_about` | | what the attributes of a title block are taken for: `{size, tags: [{tag, prompt, graph, person}]}`; `graph` is the number of the graph in ГОСТ Р 21.101 or null, `person` says that it is the name, the day or the signature of one of the people | no | yes |
| `stair_measure` | `target` (a stair), `norms?` (`th`, `ru`) | C15.3: what the stair measures and what the norms miss (`risers`, `treads`, `riser_heights`, `riser_spread` ...) | yes | no |
| `section_bands` | | C14.2: the layers of the walls as bands of a cut, for a section of the screen: `{bands: [{guid, normal, edges, rgb}], total}` | yes | no |
| `get` | `guid` (IFC) or `handle` (drawing) | IFC: all attributes, properties and quantities of one element, and for a product `placement: {origin: [x, y, z], angle}` (where it stands, world metres; the turn of its x axis, degrees counter-clockwise; `rotate` turns about this origin when it gets no `about`). Drawing: `{h, g, ty, layer, color, linetype, lineweight, geom, geom_editable, bbox}`, for an INSERT also `block`, the name of its block; `geom` has the keys that `set_geom` takes | yes | yes |
| `pick_at` | `x`, `y`, `tol` (drawing units, greater than 0), `skip_layers?`, `hidden_layers?`, `geom?` | `{hits:[{h, g, ty, layer, dist, bbox}]}`: the entities within `tol` of the point, nearest first, at most 10; a block's content answers as its INSERT. Layers that are off or frozen in the drawing do not answer, nor those in `skip_layers`; with `hidden_layers` exactly these do not, whatever the drawing says (a screen that shows other layers than the file). With `"geom": true` each hit also has `geom`, the shapes to outline (`{k: line\|poly\|circle\|arc\|point, ...}` in drawing units; a hatch gives its boundary), and `geom_truncated` when a very big entity was cut short (outline its `bbox` then). (`pick` is the pixel pick of a view; `pick_at` works in drawing units) | no | yes |
| `line_circles` | `block?` | `{total, circles:[{center, radius, pieces, deviation, handles, block?}], arcs:[{..., a0, a1}]}`: the circles and arcs that the drawing holds as straight pieces, `LINE`s end to end or one `LWPOLYLINE`, as some programs write them, in the model and in the blocks (`block` names the one it is in, the numbers are those of the block). An arc goes counter-clockwise from `a0` to `a1`, degrees. `deviation` is how far the farthest corner is from the curve (a program may round its corners). With `block` only those of this block and of the blocks in it. A hit of `pick_at` that is a piece of one carries it as `circle` or `arc`, with `line_circles`, how many the drawing has. `make_circles` puts circles and arcs in their place | `not_supported_for_format` | yes |
| `snap_at` | `x`, `y`, `tol` (drawing units, greater than 0), `kinds?` (any of `end`, `intersection`, `mid`, `center`, `node`, `nearest`; all by default), `skip_layers?`, `hidden_layers?` (as in `pick_at`) | `{snap: {x, y, kind, h, dist} \| null}`: the one point of the drawing that a point near `(x, y)` is drawn to. The kinds win in the order given here when several are within `tol`; within one kind the nearest point wins. `intersection` is of two different entities (lines, circles and arcs) | no | yes |
| `linetypes` | | `{drawing:[...], standard:[...]}`; every entry is `{name, description, pattern, in_drawing}`. `drawing` are the linetypes the drawing has (`ByLayer` and `ByBlock` left out; a solid line has an empty `pattern`), `standard` the ones of the standard set (DASHED, HIDDEN, CENTER, PHANTOM, DOT, DASHDOT, DIVIDE, BORDER, each also in the `2` and `X2` size) that it does not have yet. A `pattern` is lengths in drawing units: positive a dash, negative a gap, zero a dot. For a picker: a `name` from either list can be given to `set_linetype` | `not_supported_for_format` | yes |
| `select` | `box?` `[x0,y0,x1,y1]` with `mode?` (`inside`, the default: what lies in the frame as a whole; `touch`: what has something in it), `like?` (a handle: the same type on the same layer, for an INSERT the same block on any layer), `block?` (a name), `types?`, `layers?`, `handles?`, `hidden_layers?` | `{count, handles, by_type, bbox, length, lines, area, shapes, locked}`: the entities of the drawing that answer to all of it, without a question all of them; hidden layers are left out, and those on locked ones are counted in `locked`. `length` is the sum of the lengths of the `lines` entities that have one, `area` that of the `shapes` closed ones. At most 200 000 handles | `not_supported_for_format` | yes |
| `find_walls` | `layers?`, `hidden_layers?`, `mm_per_unit?` | the walls of a plan that somebody else drew: `{layers, mm_per_unit, walls: [{id, a, b, thickness_mm}], doors, windows: [{id, a, b, at, width, width_mm, wall, sure}], rooms: [{id, pts, clear, area_m2, label_at, name, kind}], other_layers}`. Without `layers` the likeliest layer is taken, by its name or by the rooms that its lines close in. `sure: false`: a gap in the wall without anything that says door or window. `pts` goes along the middle lines of the walls, as a room of a house sketch does: with `sketch_add` (`room {pts, name, kind}`, `door` or `window {at, width}`) the proposals become a sketch | no | yes |
| `find_text` | `text`, `case?`, `whole_word?`, `limit?` (1000), `hidden_layers?` | `{count, places, elsewhere, truncated, hits:[{h, part, ty, layer, text, n, bbox, measured?}]}`: where the words stand on the sheet, in TEXT, MTEXT, attributes, tables, leaders, dimensions and inside blocks. They are found as they are read: the formatting codes of MTEXT are looked past, `%%c`, `Ø` and `⌀` are one sign, a new line is a space, and without `case` ё is е. `h` is the entity of the drawing, `part` names the text for `only` of `replace_text`, `n` is how often the words are in it, `measured` marks the number of a dimension, which is no text that can be replaced. `elsewhere` counts the texts that the sheet does not show (paper layouts, hidden layers, blocks that stand nowhere) | `not_supported_for_format` | yes |
| `preview` | `action`, `target?`, `targets?`, `params` as for `edit` | what one of `trim`, `extend`, `fillet`, `chamfer`, `offset`, `join`, `stretch` would do, and `add` of a `DIMENSION` with `of`; nothing is done. `{gone, come, changed, deleted, created, ...}`: `gone` and `come` are the shapes that would go and come, as in `geom` of `pick_at`. A dimension answers `{kind, text, measure, come}`, and its number is a shape `{k: "text", p, s, h, rot, w}`. For a screen that shows it under the finger | `not_supported_for_format` | yes |
| `blocks` | | `{blocks:[{name, entities, count, duplicates}]}`: the blocks of the drawing that can be inserted (not layouts and not the anonymous ones that dimensions and hatches make). `count` is how many stand in the model (a row or a grid of an INSERT counts each, a dynamic block with a size of its own counts under its name), `duplicates` how many of them stand exactly on another one | `not_supported_for_format` | yes |
| `measure` | `handle`, or `handles:[...]` | `{handle, type, units, length?, perimeter?, area?, area_if_closed?, sector_area?, closed?}` in drawing units and square units: LINE, ARC, CIRCLE, ELLIPSE and its arcs, SPLINE, polylines light, old and in space (bulges count as arcs; an open one gives the area its closing chord would enclose as `area_if_closed`), HATCH, SOLID; another type is `not_supported_for_format`. With `handles` the sums `{count, units, length, lines, area, shapes}` | `not_supported_for_format` | yes |
| `measure_points` | `points` (`[[x, y], ...]` or, for a point in space, `[[x, y, z], ...]`: all of them the same), `kind` (`distance`: two points; `angle`: three, the vertex is the second; `area`: three or more) | `distance`: `{kind, distance, dx, dy, angle}`; `angle`: `{kind, degrees, degenerate}`; `area`: `{kind, area, perimeter, points}`, in drawing units, square units and degrees. With points of three numbers (the 3D viewer measures an IFC model so): `distance` adds `dz`, `horizontal` (the plan view) and `slope` (the rise in degrees, -90 to 90), `angle` is the azimuth of the plan view; `angle` is taken in space; `area` is the area of the outline in space (flat or not) and adds `normal` (unit vector, null when the outline has no area) and `flatness` (the largest distance of a point from the plane of the outline: 0 for a flat one). Points of two and of three numbers in one request are refused (`bad_args`). It reads no document: it needs no `session` (a request that names one is answered the same) and works on points only | `not_supported_for_format` | yes |
| `extract_texts` | | the words of a file that a person reads, for translation: `{count, texts:[{id, type, text, layer}]}`. IFC: `type` is `NAME`, `DESCRIPTION`, `OBJECTTYPE`, `LONGNAME` (of every object, type, storey and space) or `PROP` (a text value, `IfcLabel` or `IfcText`, of a single-value property on the element itself; not the sets of the standard catalog `Pset_*` and `Qto_*`, which this build does not write); `layer` is the class; `id` is `<GlobalId>#<Attribute>` or `<GlobalId>#prop:<set>::<property>`. A drawing answers `bad_args` here: the app reads the texts of a drawing through its own JNI calls (`TEXT`, `MTEXT`, `ATTRIB`, `ATTDEF`, `id` is the handle) | yes | no |
| `apply_texts` | `texts:[{id, text}]` | puts the texts in. IFC: reply `{applied, steps, unchanged, unknown, failed:[{id, error}]}`; the change is `edit_batch` steps of the history (one for the attributes, one for the property values; a batch takes at most 1000 edits), so `undo` that many times gives the first texts back, and a text that equals the present one is not an edit. A drawing: through the app's own JNI call, not here | yes | no |
| `find` | `selector`, `limit` (default 1000) | `{total, returned, items:[{guid, class, name, ...}]}` | yes | no |
| `find` by words | without `selector`: `text?`, `storey?` (GlobalId or name, `"-"`: on none), `kinds?` (those of `takeoff`), `as_kinds?` (`{"column": ["column"], "колонна": ["column"]}`: words that name a kind in the language of the one who asks), `limit?` (default 1000) | the elements on the screen, storey by storey, kind by kind, by name with numbers as numbers: `{total, rows, returned, items:[{guid, class, name, kind, storey, tag?, type?, in?, count?}]}`. Every word of `text` has to be in the name, the tag, the type, the storey, the class or the name of what the element is a part of, or to begin its GlobalId (6 letters and more, large and small told apart). Bars of one name in one element are one row with their `count`; `in`: what they lie in | yes | no |
| `rooms` | `storey?` | what a person walks through: `{total, rooms:[{storey, storey_name, guid?, name?, long_name?, area, floor, top, label_at, outline, holes}]}`: every `IfcSpace`, and on a storey without any the rooms that its walls enclose, which have no name | yes | no |
| `summary` | | C18.5, where an agent starts: `storeys:[{guid, name, elevation_m, elements, classes:{IfcWall: n, ...}}]`, `outside_storeys`, `systems:[{guid, name, predefined_type, elements}]`, `mep_check` and `model_check` (`errors`, `warnings`, `counts` by code), `file: {name, bytes, rev, unsaved}`. Then `find` and `get`. A drawing answers what `info` answers | yes | yes |
| `penetrations` | `system?`, `storey?` (GlobalId or name) | C17.1: `{total, without_opening, penetrations:[{segment, host, host_class, host_name, storey, at, dir, depth, angle, size:{shape, diameter \| width, height}, systems, opening}]}`: every passage of a segment of a pipe, duct or cable carrier through the body of a wall or a slab; `at` is the middle of the passage on the axis, `depth` its length, `angle` the angle to the normal of the host (0 = straight through), `opening` the opening that is there already (or null) | yes | no |
| `penetration_table` | `system?`, `storey?`, `format?` (`json`, `csv`) | C17.4: one row per opening for a run, in the columns of `mep_openings.csv` of SIKKATU, whole millimetres: `id` (the opening), `wall` (the host, a wall or a slab), `level`, `kind` (`sewer`, `condensate`, `water`, `refrig`, `vent_out`, `vent_in`, `cable`, `riser` for a pipe through a slab), `device` (the segments), `shape` (`circle`, `rect`), `w_mm`, `h_mm`, `d_mm`; in a wall `offset_mm` (from the start of its line) and `axis_z_mm` (from the floor of its storey), in a slab `x_mm`, `y_mm` (from the origin of the storey); `z_mm`, `depth_mm`, `slope_deg` (through a wall: the slope of the run from the horizontal; through a slab: from the vertical), `sleeve`, `source`; in JSON also `host_class`, `host_name`, `systems`, `segments` with their sizes. Rows by host, then by `offset_mm`. `csv` gives the 18 columns as `text` (`,` between cells) | yes | no |
| `spaces_detect` | `storey` (GlobalId or name) | C14.4: the rooms the walls of the storey enclose: `{storey, total, spaces, derived, rooms:[{outline, holes, area, perimeter, height, height_from, volume, walls, label_at}]}`. The middle lines of the walls (and of the boundaries `add_boundary`) make a plane graph; its faces less the wall bodies are the rooms, in whole millimetres. `height` is from the top of the floor slab to the bottom of the slab above (`height_from: slab`), else to the top of the walls round it (`walls`); `label_at` the point inside farthest from the edges. `spaces` and `derived` count the `IfcSpace` of the storey and those made by `add_spaces` | yes | no |
| `quick_report` | `guid` | C14.6, "Сведения": the numbers of one element. A wall: `length`, `thickness`, `height`, `area_gross`, `area_net` (less its openings), `volume`, `openings`, `justify`, `layers:[{material, thickness}]`; a room: `area` (of its floor), `perimeter`, `height`, `volume`, `walls`; a slab or a roof: `area` (of its upper side, along the slope), `area_plan` (of a pitched one: its projection), `perimeter`, `thickness`, `volume`; a segment or fitting of a run: `length`, `diameter`, `systems`, `run: {elements, length, length_by_class, open_ends}`; a bar or a mesh (`kind: "rebar"`): `count`, `diameter`, `steel`, `bar_length`, `length` of all, `mass` (kg), `bars: [{count, diameter, length}]` when they differ, `step`, `step_across`, `host: {guid, name, kind}` (the concrete it lies in), `differs` when it is drawn with another size than written. Always `guid`, `class`, `name`, `storey`, `kind`. Areas and volumes are those of the body: a wall with a level top is its length by its height, one under a roof or a curved one counts by its middle plane. `volume` is of the closed body with its openings cut out; an element with openings also has `volume_gross` (a slab `area_gross` too) and `not_cut`, true when they could not be cut | yes | no |
| `element_sizes` | `guid` | what of an element has a size that `resize` sets, who else has it and of what concrete it is: `{guid, class, name, kind, sizes: [{name, value}], keep: [...], round, such: {count, by, guids}, bars, openings: [{guid, name, center, width, length \| diameter, auto?}], flat, concrete: {name, class, such}}`. `sizes`: `thickness` of a slab, a raft, a pile cap; `width` and `depth` of a column (its sides along X and Y) and of a beam (its width and height); `width` alone of a round section. `keep`: what may stay where it is, the first one does. `such.by`: `shape` (one body handed out to several), `type`, `profile`, `layers`, `floor` (slabs of one storey of a SIKKATU house). `alike`: how many more elements of the kind have this size, wherever they have it from. An element without one has `no_size` with the refusal in its place, of `concrete` `no_concrete`; lengths in metres |
| `takeoff` | `storey?` (GlobalId or name), `kinds?` (one or a list), `waste?` (percent, 0 to 100: a number for all kinds or `{"wall": 5, "roof": 10}`), `elements?`, `format?` (`json`, `csv`) | The bill of quantities: `{total, count, totals: {<kind>: {count, ...sums}}, rows:[{kind, count, ...}]}`. Elements that are bought or built alike are one row: the same `type`, `material`, size (`thickness`, or `width` and `height`, or `diameter`, in metres), `external`, `system` (the kind of the system of a run), of a window and a door also `mark`, the `Tag` when that is letters and a number; a room is a row of its own (`name`, `guid`). `kind`, in this order: `wall`, `slab`, `roof`, `covering`, `window`, `door`, `column`, `beam`, `member`, `plate`, `pile`, `footing`, `stair`, `rebar`, `formwork`, `fixing` (embedded parts, anchors, bolts), `railing`, `pipe`, `duct`, `cable`, `run`, `fitting`, `equipment`, `furniture`, `other` (with `class`), `space`. Sums where they mean something: `length`, `area` (a wall: one side less its openings; a slab: from above; a roof: along the slope; a window or a door: its width by its height; a duct: its sheet), `area_gross` (with the openings), `area_plan`, `perimeter`, `volume` (openings cut out); every one is the sum of the numbers of its elements rounded to three decimals. A `column`, `beam`, `member` or `plate` of steel (by its material) has its `mass` at 7850 kg/m³, and its volume is added up unrounded: a thin section has a few cubic decimetres. Nothing is left out or counted twice: `unmeasured` elements of a row have no body, `not_cut` still have their openings in; the slabs of an `IfcRoof` are the roof, the flights of a stair the stair, an assembly without a body is its parts. A run of another program is measured by its body, bent pipes and ducts along their axis; `diameter` is then the outer one unless the file gives the nominal one. `rebar` are the reinforcing bars, whatever slab, wall or cage they are part of: `count` bars (one `IfcReinforcingBar` is often a whole row of them: its bodies are counted), `steel`, `diameter`, `bar_length`, the sums `length` and `mass` (kg, 7850 kg/m³); a size is taken from the type, then from the bar, then from its body, and `differ` counts the elements whose body is another one than their words say; a mesh has `diameter_across`, `step` and `step_across`. A model with bars also gets `steel: {mass, rows:[{steel, diameter, count, length, mass}], in: {<kind>: {count, volume, mass, per_m3}}, mass_loose}`: the schedule by steel and diameter, the steel in a cubic metre of the walls, slabs and so on that the bars are part of, and the mass of the bars that are part of nothing. `formwork` are the boards of the concrete, one row for each kind of element that they are `of` (see `formwork`), with their `area`; they are not elements, so `count` of the reply does not have them, and no waste is added. With `waste` a row and a total also have `waste` and what has to be bought, beside the measured numbers: `area_with_waste` and `volume_with_waste` of walls, slabs and roofs, `length_with_waste` (and the mass) of bars, `length_with_waste` (and the volume) of columns, beams, members and piles, `volume_with_waste` of plates, footings and stairs, `length_with_waste` of runs (and the sheet of ducts), `area_with_waste` of coverings, `count_with_waste` of the rest, whole pieces row by row; rooms have none. With `"elements": true` also `elements:[{row, guid, name, storey, ...sums}]`, `row` the place in `rows` | yes | no |
| `compare` | `with` (the older version: `{"session": N}` or a number, `{"file": "NAME"}` or a text, `{"saved": true}` for the file of this session as it lies on the disk), `tolerance?` (metres of a model, 0.0005 by default; units of a drawing, a tenth of a millimetre by default) | What this document has that the older one had not: `{format, same, total, totals: {added, removed, changed, unchanged}, renumbered, tolerance, changes: [...]}`. One edit is one entry of `changes`; what followed from it stands in its `with`. See *Two versions* below | yes | yes |
| `rebar` | `guid?` | The reinforcement by positions: bars of one diameter, steel and shape are one position. `{count, mass, positions: [{mark, given, diameter, steel, form, length, sides, inside, angles, sketch, count, total, mass}], in: [{guid, name, class, storey, count, mass}]}`. `mark` is the number that the model gives it (`given`), else the next free one. `length` is the length to cut, along the axis: a corner that is drawn sharp is bent round the smallest mandrel (SP 63.13330.2018, 10.3.33); where the model itself says the length (`BarLength`) and the body agrees, that one. `sides` in millimetres, over the outer faces, of a stirrup between the inner ones (`inside`); `angles` in degrees; `sketch` the shape as points without a scale. `form`: `straight`, `angle`, `u`, `z`, `crank`, `hook`, `hooks`, `stirrup`, `ring`, `bent`. With the `guid` of a bar: `{guid, face, laid?, frozen?, position, same, host, together}`, all bars of its position and all that lie in the same concrete; `face` is `lower`, `upper`, `level`, `upright` or `ties`. With the `guid` of a slab, a beam...: `{host, bars, positions}`. Meshes have no position | yes | no |
| `rebar_rule` | `guid` | how the bars of a slab, a wall, a column, a line of beams, a footing or a straight flight of stairs lie or would lie: `{guid, name, class, kind, sizes, rule, laid, line, alike, like?, amounts, least_by?, bars: {laid, frozen, others}, concrete, strength: "not_checked"}`. `rule` is the one that stands in the element, or the least that SP 63.13330.2018 lets lie in it (`laid: false`, `least_by` names the clause). `kind`: `slab`, `wall`, `column`, `beam`, `footing`, `stair`; the words of a rule are those of `lay_rebar`. `line`: how many elements are laid together (the beams of a line, slabs that are poured at once). `alike`: how many more elements of the model have these sizes; `like`: one of them that is laid already, `{guid, name, rule}`. `amounts`: `[{what, now, unit}]`, the steel in cm² on a metre or in the section. `bars`: how many of them the program laid, how many are held by a person, how many are of others. `columns` `{count, reach}`: on how many columns a slab hangs without beams (or how many stand on a raft), and how far past their faces additional bars go by the span, metres. `left_out`: how many bodies of a stair are no straight flight and stay without bars. What cannot be laid has `no_rule` with the refusal in the place of `rule` | yes | no |
| `formwork` | `storey?` (GlobalId or name) | How many square metres of boards the concrete takes: `{area, soffit, side, concrete, count, kinds: [{kind, count, area, soffit, side, concrete}], elements: [{guid, name, kind, storey, area, soffit, side, concrete}], no_material}`. Every element whose concrete is known (it has bars, is a footing or a pile, or the model says its class) is measured face by face: `soffit` are the lower faces, `side` those that stand; what looks up, what lies on the ground (footings, grade beams, slabs on the ground: `raft`), the foot of a column or a wall, and every place where concrete touches concrete need no boards. Edges of openings count, the openings themselves do not. `concrete` is what is poured into an element, cubic metres: a place that two bodies fill belongs to one of them (the slab before the beam, the beam before the column, the column before the wall), so the sum is the concrete of the house. Piles take no boards; what comes to the site finished is left out: elements that the model calls precast (`Pset_ConcreteElementGeneral.CastingMethod` or `ConstructionMethod`) and driven piles (`PredefinedType` `DRIVEN`, or `ConstructionType` precast; not those with `CAST_IN_PLACE`). `no_material` is `[{kind, count, guids}]` of the columns, beams, slabs and stairs that have no material at all: they are not in the numbers. `kind` as in `takeoff`, with `raft` and `grade` (a grade beam) | yes | no |
| `pours` | `waste?` (percent, 0 to 100) | What is poured at one go, in which order, and how much concrete each time: `{count, concrete, order, waste, pours: [{no, what, part?: {n, of}, storey, level, top, kinds, classes: [{class, concrete}], concrete, order, formwork: {soffit, side, stop_ends}, bars, steel, after, joints, elements: [{guid, name, kind, concrete, of?}]}], joints: [{guid, name, of, at, normal, first, area, cuts, bars, stand_out, problem?}], written: {count, same}?, no_material}`. A house is poured from the ground up: `piles`, `base` (what is in the ground), then for each storey `posts` (its columns, walls and stairs up to what lies on them) and `floor` (slabs and beams, `roof` too). `no_material` as in `formwork`. A joint of `add_joint` parts a stage once more; `after` are the numbers of the pours that have to be there before it. Every cubic metre belongs to one pour, so the sum is the `concrete` of `formwork`; `order` is with the waste, to the next 0.1 m³; `of` is the whole of an element that is poured in two goes. `stop_ends` are the boards at the joints, `bars` and `steel` (kg) what lies in a pour first. Of a joint `at` is a point of its plane and `normal` the way across it, `first` the side that is poured first (`low`: where `normal` looks away from), `area` the concrete it goes through, `bars` how many go through it, `stand_out` how far the longest of them stands out of the first side, metres. `problem`: `parts_nothing` (walls that hang together elsewhere), `cuts_nothing`, `no_element`. `written` tells of the groups of `write_pours` | yes | no |
| `rebar_check` | `norm?`, `stock?`, `steels?`, `environment?`, `codes?`, `storey?`, `guids?`, `limit?`, `as_notes?` | Whether the reinforcement can be tied together and keeps to a code: `{norm, note, stock, checked: {bars, elements}, skipped, errors, warnings, info, counts: {code: {findings, places}}, findings: [{code, severity, count, has, needs, unit, hosts: [{guid, name, class, storey}], hosts_total, of, bars, guids, at, clause?: {doc, clause}, move?: {side, by, way, vector}, msg}], findings_total, starters, without_bars, codes}`. `norm`: `"sp63"` judges by SP 63.13330.2018 and SP 430.1325800.2018, `"none"` (the default, a model does not say which country it is for) the geometry alone, and `skipped` names the codes that were not judged. `stock` is the longest bar that is sold, 11.7 m, or the list of them. `environment`: `dry`, `damp`, `outdoor`, `ground`, for the cover; footings and piles are in the ground. `guids`: only these elements or the concrete of these bars. The codes: `joint` (two bars in one place; bars that touch are none), `opening` (through an opening, a sleeve, a pipe, a duct), `outside`, `long`, `bend`, `lap`, `reach`, `cover`, `gap`, `far`, `step`, `least`, `thin`, `short`, `position`, `loose`; of the embedded parts `embed_bar` (their anchors run into bars; `move` has the `guid` of the part), `embed_off` (not flush with the concrete), `embed_deep` (less than 30 mm over the ends of the anchors), `embed_edge` (an anchor too near to the edge). Distances are those of axes and radii, a bar with ribs 1.08 of its number, up to 2 mm is left to the hand, and `gap` is asked of bars that go beside one another for more than 0.5 m. All bars of two elements that meet are one finding: `count` places, `has` and `needs` of the worst one in `unit`, `of` the kinds of bars (`lower`, `upper`, `level`, `upright`, `ties`), `guids` the bars of the first kind (`bars` of them), then those of the second one or what they go through. `move`: the least shift that frees all of it, `by` millimetres for the bars of kind `of[side]`. `starters`: bars that look out of the concrete by ten diameters or more, they wait for the next ones. `without_bars`: slabs, beams, columns, footings and piles that have none `steels` gives a steel of the model its class in the code, `{"SD40": "A400"}`; without it, and without `stock`, both are taken from the calculation beside the model (`stock_from: "results"`). The class of the concrete is read from the name of its material or from its description. | yes | no |
| `rebar_schedule` | `storey?`, `guids?`, `stock?`, `spare?`, `with?`, `format?`, `lang?`, `title?` | All that is needed to buy, cut and bend the reinforcement: `{count, mass, stock, spare, numbered, positions: [{mark, given, diameter, steel, grade, form, length, sides, inside, angles, sketch, count, total, mass, mass_each, guids}], others: [{guid, name, class, steel, bars, mass}], steel: [{steel, standard, diameter, count, length, mass}], elements: [{names, class, kind, count, storeys, guids, bars, positions: [{mark, count}], by: [{steel, diameter, mass}], mass}], cutting: [{steel, diameter, bars, least, used, waste, plans: [{times, stock, pieces: [{mark, length, count}], rest}], too_long}], buy: {bars: [{steel, diameter, stock, count, length, mass}], wire: {knots, diameter, length, mass, per_knot}, chairs, spacers}, embeds?: [{mark, by, name, count, mass_each, mass, steel, guids}], changes?}`. Masses in kilograms, lengths in metres, those of `cutting` in millimetres. `elements`: elements with the same bars are one entry, `mass` and `by` are those of one of them. `stock`: the length of the bars that are sold in metres (11.7), or a list of up to 6 (`[10, 12]`), and so it is in the reply. `cutting`: every bar is filled as well as the pieces that are left allow, a cut takes 5 mm; `least` bars of the longest length are what no plan can go below, `waste` in per cent, `too_long` are positions longer than a bar. `buy.bars` has `spare` per cent more (5), whole bars. `wire`: 0.3 m of 1.2 mm for every place where bars that cross touch. `chairs` under upper bars of slabs and `spacers` stand 1 m apart, under bars of slabs and walls 50 diameters when that is less. `others` are meshes and cages written as one body: they are in `steel` and `elements` and not in `cutting`. `with` (as `compare` takes it) adds `changes: {positions: [{change: added, removed, shape or count, mark, was?, now?}], steel: [{steel, diameter, was, now}]}` against an older version. `format: "dxf"`: `{text, sheets: {tables, paper_mm}}`, the schedules as a drawing with the sketches (`lang`), columns by GOST 21.501-2018 forms 5 and 6 and GOST R 21.101-2026 form 7. `format: "bvbs"`: `{text, left_out}`, the positions for a bending machine (BVBS 3.1, BF2D); `left_out` are the marks that do not lie in one plane or have bends of several radii Without `stock` the lengths are those of the calculation beside the model (`design.stock_mm`), and `stock_from` is `"results"`; without one, 11.7 m. | yes | no |
| `site` | `guid?`, `lang?` (`en`, `ru`, `zh`, `es`, `th`), `with?` | The reinforcement for those who tie it. Without `guid` the elements with bars in the order that a house is built in: `{count, elements: [{n, title, mark, kind, names, storey, guids, concrete, volume, size, bars, mass, box, steps, tally, danger?}], tally: {all, ok, wrong, old, left}, loose: {count, guids}?, strength?}`; an element is a body, beams in one line, or slabs that are poured together, and its `mark` is that of the working drawings; `loose` are bars that lie in no element. With the `guid` of an element, or of a bar in it, what is done and what is looked at; see *Bars on the site* |
| `site_report` | `path` (or `file` together with `session`), `guids?`, `checks?` (`true`), `steps?` (`false`), `title?`, `author?`, `lang?` | write: a PDF of the elements (`guids`, or all): with `checks` a picture of each with its bars, what is looked at with the numbers of the model, what was found, by whom and when, the photographs, and a page with what the model says for the certificate of hidden works and empty lines for names, dates and signatures; with `steps` a picture of every step and what is taken for it. `{pages_total, elements, photos, path, bytes, pictures_left_out?}` |
| `color_options` | | What a model can be coloured by: `{total, properties:[{path, set, name, count, numbers, distinct, min?, max?, unit?, use_of_strength?, sets?}], measures:[...]}`. `path` goes behind `property:`, a name of `measures` behind `measure:`. `count` elements have the property, with `distinct` different values (at most 100 are counted). `numbers`: all of its values are numbers, from `min` to `max` in `unit`; lengths, areas and volumes are in metres whatever the file writes them in, the others in the unit of the file. A property that stands in several sets under one name also comes once for all of them (`set` is `*`, `sets` how many). `use_of_strength`: by its name it says how much of its strength an element uses (`Utilization`, `Utilisation ratio`, `DCR` ...) | yes | `not_supported_for_format` |
| `paint` | `color_by`, `scale?`, `values?`, `no_value?`, `filter?`, `highlight?` as `view` takes them, `names?` | The colours of the elements without a picture: `{ids, rgb, row, shown, number?, legend, scale?}`. The entry `i` of `rgb` (the colour as a number, `0xRRGGBB`), `row` (its row of `legend` or `null`), `shown` (`0` not shown, `1` a shadow, `2` shown) and `number` belongs to the element `ids[i + 1]`. With `names` also `name`, `class` and `storey` of every element. A row of `legend` for what has no value has `none: true`. The screen of the app changes its colours with it and keeps the geometry | yes | `class`, `model` and `values` only |
| `layouts` | | C30: the paper layouts of a drawing in the order of their tabs: `{layouts: [{name, tab, paper: [w, h], viewports: [{h, center, size, scale, frozen}]}]}`; `scale` is model units per paper unit (50 for 1:50), `frozen` the layers frozen in the viewport | `not_supported_for_format` | yes |
| `sketch` | | C25: the house sketch read back with the checks of Sikkatu (see *House sketch* below): `{sketch, ok, issues, plot, rooms, storeys, openings, stairs, entries, north}` | `not_supported_for_format` | yes |
| `bbox` | filters (below) | `{bbox:[x0,y0,z0,x1,y1,z1], size, center, count, unit, core_bbox?, far_elements?}` | yes | yes |
| `pick` | the `view` parameters, `at:[x,y]`, `tolerance` (pixels, default 3, at most 20) | `{at, size, hit, near:[...]}`: the element under that pixel | yes | yes |

`selector` is the IFC selector language, for example `IfcWall`, `IfcWall, Pset_WallCommon.IsExternal=TRUE`.
Subtypes count: `IfcWall` also finds `IfcWallStandardCase`.

`bbox` filters (all optional, they combine with AND): `guid`, `guids`, `selector` (IFC), `class` (the exact
class name), `layer` (drawings), `storey` (IFC). Without a filter the reply may hold `core_bbox` and
`far_elements`: the box of the main part of the drawing and how many elements lie outside it (see §4).
Unknown GUIDs are listed in `unknown_guids`; if nothing matches at all the answer is `not_found`.
`unit` is `"m"` for IFC and the drawing's own unit (or `null`) for drawings.

`pick` renders the same picture `view` would and looks up the element at pixel `at` (origin at the top
left of the picture). `hit` is the nearest element within `tolerance` pixels, or `null`; `near` lists up to five
elements around the point, nearest first, each with `guid`, `class`, `name`, `storey`, `layer`,
`distance_px`. Thin lines of a drawing need a tolerance of 3 to 6 pixels.

**Scene of a drawing.** Each element of `scene.prims` has a kind `k`: `LINE`, `POLY`, `CIRCLE`, `ARC`, `TEXT`,
`POINT`, `FACE` and `FILL`, with the handle `h`, the layer `l`, the colour `col`, the identity `g`, the source type
`ty`. A `FILL` is a filled region: `loops` is a list of closed loops, each a flat `x, y, z` list, and the
**even-odd** rule says what is inside (holes and islands as the file has them). A hatch is made of a `FILL` (solid
fill, and the light fill under a pattern of lines) and of `LINE` primitives that carry the same handle (the lines
of a pattern, the edges of the boundary); a table is lines (the grid) and `TEXT` (the cells), also under one handle.
The pattern data in a file is **already** scaled and turned, so it is not scaled again. Limits: 20 000 pattern
lines for one hatch and 400 000 for a scene; what is left out is named in `warnings` (`hatch_without_boundary`,
`hatch_too_many_loops`, `hatch_pattern_missing`, `hatch_pattern_too_dense`). `view` paints a `FILL` and writes
text with a vector font (DejaVu Sans, a subset); the size of a `TEXT` is its capital height.

**Text where the file puts it (stage C22).** The core places every `TEXT` and `MTEXT` by the rules of DXF before it
gives the scene, so `p` of a `TEXT` primitive is always the **left end of the baseline** of one row, turned by `rot`,
and every program draws it from there:
* TEXT: the horizontal (72: left, centre, right, aligned, middle, fit) and vertical (73: baseline, bottom, middle,
  top) alignment and the alignment point; *middle* (72 = 4) is the centre in both directions. *Aligned* and *fit* run
  from the insertion point to the alignment point: *aligned* scales the height, *fit* keeps the height and stretches
  the letters.
* MTEXT: the attachment point (71), the line spacing factor (44) and the width (41). The top of the block is the top of
  the capitals of the first row, its bottom the baseline of the last; rows are `LINE_STEP` = 1.6 × factor × height
  apart and each row is aligned by its own width, so a text of several rows gives one `TEXT` primitive per row. A row
  wider than the width is wrapped at spaces (a word is never cut); a width of 0, or the 10 that a reader gives to an
  MTEXT without one, does not wrap.
* `w` (optional): the width the row must have on the screen, in drawing units. It is there when the letters are
  stretched (*fit*, *aligned*, the width factor of the style) or when the core measured the row (dimensions, cells of
  tables); a screen with its own font stretches the row to this width.
* The height of a cell of a `TABLE` with no height of its own is that of its cell style, then that of the table style
  (title, header, data), then the height of the content.

The file is not changed: the bytes of an open and save without edits are those of the source.

**What a drawing refers to.** The objects come in the order in which they lie on one another (`SORTENTS`). Besides lines
and letters the scene has:

* a mask (`WIPEOUT`): a `FILL` with `"ty": "WIPEOUT"`, to be painted in the colour of the sheet, over what comes before it;
* a body (`3DSOLID`, `REGION`, `BODY`): its edges as lines and one `MESH`, which tells how many `triangles` its
  surface has (`view` shows it). A body is there whole or not at all: one that cannot be put together keeps the lines that the file has stored
  for it, and is counted in `unsupported` when there are none;
* a line without an end (`XLINE`, `RAY`), cut where the rest of the drawing ends;
* a picture (`IMAGE`): `{"k": "IMAGE", "file", "at": [three corners], "edge": [...]}`, a page of a PDF (`UNDERLAY`) as lines, and
  another drawing (`XREF`) with its layers named `NAME|LAYER`. The file is looked for beside the drawing: by the end of the
  path that the drawing says, then by its name in the folders below, three deep. What is not found has its frame and
  its name on the sheet, and is counted in `unsupported`.

**A page of a PDF.** `new_dxf {"pdf": {"file": "plan.pdf", "page": 1, "scale": 100}}` makes a drawing in millimetres of what
is drawn on the page: lines, arcs, circles, fills and texts, on the layers that the PDF has, or by the width and the colour
of the pen (`PDF 0.50 mm`) when it has none. A white fill becomes a mask. `scale` is how many times smaller the paper is;
without it the one that the page says is taken, and `known: {"p": [x1, y1, x2, y2], "length"}` reckons it from two points of
the paper (mm from its lower left corner) and what is really between them. The reply has `pdf`: `{page, pages, scale,
scale_from: "page" | "given" | "known" | "none", layers, lines, ...}`. A page that is only a picture is refused
(`pdf_page_is_picture`). Letters that were printed as curves stay curves.

### Bars on the site

`site` with a `guid` tells how an element is tied and what is looked at before the concrete comes. Nothing of it is written in the
model: it is found from the bars as they lie, and nobody needs a network for it.

* `steps`: one after the other, `{n, what, title, text, lines, count, guids, way?, take?, zones?, high?, faces?, zero?}`. `take` is what the
  step puts in, by position: `{mark, diameter, steel, length, count, step?, steps?, guids}`; `step` is the one that most bars lie at,
  `steps` the least and the largest where some lie at another one. A slab: spacers, the lower net from below up, what goes round the
  edges, the chairs, the upper net, starters. A beam: the upper bars that go through on trestles, the stirrups on them, the lower
  bars, those over the supports. A column: the starters, all stirrups over them, the upright bars, the stirrups at their marks;
  without starters a cage that is tied lying. A wall: upright bars, level ones, U-bars. `zones` are the stirrups by their steps,
  millimetres from the bottom, or from the end of a beam that `zero` is the place of. Every bar is in one step.
* `checks`: from five to eight, `{what, title, want, how, values, by?, twice?, answer?}`: `bars` (diameter and class), `count`, `spacing`,
  `cover`, `laps`, `props` (chairs and spacers), `through` (what stands out of the concrete, embedded parts), `clean`. `want` says the
  numbers of the model with how far a bar may be from its place, `values` has them without words, `by` the clause (SP 70.13330.2012,
  table 5.10). `answer` is `{state, note, n, date, author, photos, voice}`: `ok`, `wrong`, or `old` when the model wants another number
  than when it was answered. A note that somebody closes counts as `ok`: it was put right.
* `danger`: what the calculation says of a mistake there, `{mistake, carries, watch, text}`: `carries` is how many times all the loads the
  element still carries with it. It comes from the block `design` of the file of results (`watch`: the mistakes that the house does not
  forgive, `forgives`: the most delicate place of one that forgives any); this program reckons no strength. `twice` marks the check that
  finds such a mistake. Where the file has `design.parts`, `mistakes` are all of them for this element, the worst first,
  `[{mistake, carries, text}]`, and a check has `price`, the same of the worst one that a look there finds; in the list of all
  elements `least` is what the worst one leaves. `strength` says whether the file is for this model: `same`, `changed`, `other` (nothing of it is told) or `unread`.
* The mark is the one of the model, its `Tag`. Elements that one drawing does for have one mark: a bar may lie 10 mm from its place in
  another of them, and of a pair with one `Tag` one may be the other in a mirror. Where the model gives one `Tag` to elements with other
  bars, the second kind has a letter behind it, `C1`, `C1a`, and all of them have `same_mark: {mark, text}`.
* `without`: the bars of the house that the model has not, by `manifest.json` beside it: `{what: "stirrups"}` when it was written with
  `options.rebar` `main`, `{what: "all", code?, message?}` with `none` or when `left_out` has `{path, part: "rebar"}`. `rebar_schedule` and
  `rebar_check` tell it too.
* A picture of step 3: `view` with `color_by: "none"`, `dim_others: false`, `filter: {isolate_guids: [the element, the bars of steps 1 to 3],
  pale_guids: [the element]}` and `highlight: [{guids: [the bars of step 3], color: "#d84315"}]`. `site_report {steps: true}` has all of them.

### Check

| `op` | Parameters | Reply | IFC | DWG |
|---|---|---|---|---|
| `validate` | | what the schema finds wrong in the model: its structure, its types and, as `geometry.<TYPE>.<rule>`, the rules of its geometry (a direction without a length, a frame with one of its two directions): `{conformant, summary, counts, errors:[{id, guid, rule, severity, path, msg}], warnings}`; `guid` is the element that the entity belongs to. An edit is refused for a problem that it brings, never for one that was there | yes | no |
| `grid_axes` | `storey?` (GlobalId or name) | the axes of the building (`IfcGrid`), world metres: `{total, axes:[{tag, family, grid, storey, points, drawn}]}`; `family` is the list of the grid (`u`, `v`, `w`), `points` the line or the arc as the file has it, `drawn` the same with its ends out of the building, as a plan shows it. `view` draws them into a picture from straight above (`"axes": true` or `false` says otherwise) | yes | no |
| `sun` | `date` (`2026-03-22`), `guid?` (a window), `storey?`, `lat?`, `lon?`, `utc_offset?`, `north?`, `min_elevation?` | how long the sun reaches the windows on that day, in the shade that the building throws on itself: `{date, lat, lon, utc_offset, north, sunrise, sunset, total, windows:[{guid, name, storey, hours, longest, spans:[["06:32","09:10"]]}]}`. It is looked at every two minutes from the middle of a window, on the side out of the house; glass and doors throw no shade. The place is that of the `IfcSite`, the north (degrees from the axis Y to the east) that of the file; without a place `needs_place` | yes | no |
| `mesh_report` | `detail`: `"problems"` | how many products meshed, which failed, `bbox_m`, verdict | yes | no |
| `units_report` | | the unit and the real size in metres, with a verdict | yes | yes |
| `model_check` | `storey?`, `codes?` (a list), `door_approach?` (metres, 0.9), `wheelchair?`, `rebar?`, `norm?`, `stock?`, `steels?`, `environment?` | The findings of `rebar_check` come with the others, each with all that it has there; `rebar: false` leaves them out, `rebar` of the reply says by which `norm` they were judged. C16: `{errors, warnings, info, counts, findings:[{code, severity, guids, ids, msg, message, at, hint}], codes}` (below); `ids` and `message` are `guids` and `msg` again, by the names of the report of HarnessBIM | yes | no |
| `clash` | `with?` (a second model), `kinds?`, `tolerance?`, `clearance?`, `storey?`, `moves?`, `reach?`, `proxies?`, `limit?` | pipes, ducts and cable trays that run into what is built and into each other, with the shifts that free them: see *Runs against what is built* | yes | no |
| `ids_check` | `text` or `ids`, `only?`, `limit?` | the model against a file of requirements (IDS 1.0), with the edits that meet them: see *Requirements (IDS)* | yes | no |
| `loads` | `with?`; `of?`, `load?`; or `mode?`, `kind?`, `cases?`, `combination?`, `storey?`, `unit?`, `walls?` | the loads of a house, as SIKKATU writes them beside its model: what each part carries, what lies where, the way down to the piles: see *Loads of a house* | yes | no |
| `results` | `with?`; `lang?`; `all?`; `of?` with `at?` or `cell?`; or `mode?`, `what?`, `kind?`, `side?`, `cases?`, `combination?`, `storey?`, `times?`, `high?`, `unit?`, `walls?` | the results of the calculation of a house, as SIKKATU writes them beside its model: how much of its limit each part has used, how the house goes down and bends, the forces of its bars, the moments of its slabs, what a mistake of the builders leaves of each part: see *Results of a calculation* | yes | no |

`model_check` codes of this release (stairs come with stage C15); `summary` and `check` of an edit leave the reinforcement out:

| code | severity | what | threshold |
|---|---|---|---|
| `wall_crossing` | warning | two walls cross in their middles without a cut | |
| `wall_end_short` | warning | the end of a wall stops short of the body of another | 30-250 mm (less is a joint) |
| `wall_nearly_aligned` | warning | a wall continues another with a small kink | 0.5-6°, far end 20 mm or more off the line |
| `opening_overlap` | error | openings of one wall or slab overlap | 1 mm |
| `element_overlap` | warning | the turned boxes of two pieces of furniture or equipment overlap | 10 mm |
| `duplicate_element` | warning | two elements of one class with the same body at the same place, corner by corner: braces that cross have one box and are two | 1 mm |
| `storey_empty` | info | a storey contains no element | |
| `derived_orphan` | info | a derived element (`SKT_Auto`) names a source the model does not have | |
| `run_through_host` | warning | a pipe, duct or cable carrier passes a wall or slab without an opening | |
| `run_through_structure` | error | a pipe, duct or cable carrier runs into a beam, a column, a member, a plate or a footing; `hint` tells the shortest shift that frees it. `clash` tells more and checks against a second model | more than touching: a shift of 5 mm does not part them |
| `penetration_edge` | warning | an opening for a run is too near a door or window opening or the end of its wall | 300 mm (palette `openings.edge_distance`, the rule of SIKKATU) |
| `penetration_spacing` | warning | two openings for runs in one host are too near each other, edge to edge | twice the larger of the two |
| `wall_layers_mismatch` | warning | the layers of a wall add up to another thickness than its body | 2 mm |
| `space_no_slab` | warning | a room (`IfcSpace`) has no slab under it: an `IfcSlab`, or an `IfcFooting` (a raft written so, 1.3.5), whose top is in the range and whose box in plan covers the point of the floor farthest from the sides of the room; a model without any slab or footing (of the networks alone) is not judged | 50 mm above to 600 mm below its floor |
| `no_entrance` | warning | the lowest storey with rooms has no door between a room and the outside | |
| `space_unreachable` | warning | a room cannot be reached through doors (or boundaries without a wall) from an entrance or a stair of its storey; a storey with neither is not judged | |
| `door_blocked` | warning | furniture or equipment stands in front of a door, on either side, up to 1.5 m above its sill | `door_approach` deep (0.9 m), as wide as the door; `wheelchair: true`: 1.5 × 1.5 m on both sides (СП 59 asks 1.2 m on the side the door opens away from and 1.5 m on the side it opens to; the side is not told by every program, so both get 1.5) |
| `joint`, `opening`, `outside`, `long`, `bend` | error | the reinforcement, as `rebar_check` has it: bars in one place, through openings and pipes, out of the concrete, longer than what is sold, bent too tight | see `rebar_check` |
| `embed_bar` | error | the anchors of an embedded part run into bars | |
| `embed_off`, `embed_deep`, `embed_edge` | warning | an embedded part is not flush, its anchors are too near to the other side or to the edge of the concrete | 1 mm; 30 mm; 3.5 diameters of an anchor, 4 of a bent bolt, 6 of one with a plate |
| `lap`, `reach`, `cover`, `gap`, `far`, `step`, `least`, `thin`, `short`, `position` | warning | the same, by the numbers of a code: `norm: "sp63"` | |
| `loose` | info | a bar that lies in no concrete and belongs to none | |

Walls are judged by the box of their body (the long side in plan is the axis, the short one the thickness), so the
walls of any program are judged alike. The rooms of `no_entrance` and `space_unreachable` are those `spaces_detect`
finds, whether or not spaces were made. `edit` with `check: ["model_check"]` (or `check: true`) answers in
`checks.model_check` the counts and only the findings the edit brought (`new`), with `dry_run` too.

`units_report` verdicts: `ok`; `suspect_units` (IFC: the model is below 1 m on every axis or above 10 km on one;
drawing: the main part of the drawing is below 1 cm or above 100 km on its long side; the unit of the file is
probably wrong); `model_broken` (IFC: more than 5 % of the products failed to mesh); `no_units` (drawing without
a length unit); `no_geometry`. `hint` explains the verdict in words. For a drawing the size is measured on the
main part (see §4), `extent` is the full extents and `core_extent` the main part (`null` when there are no far objects).

### Runs against what is built

`clash` finds where pipes, ducts and cable trays run into beams, walls and each other, in one model or between two
releases of a building: `with` names the second model as `compare` does (`{"session"}`, `{"file"}`).

```json
{"op": "clash", "session": 1, "with": {"file": "structure.ifc"}, "kinds": ["structure"]}
```

```json
{"total": 1, "counts": {"structure": 1}, "near": 0, "checked": 12, "tolerance": 0.005, "clearance": 0, "truncated": false,
 "models": [{"runs": 40, "structure": 0, "walls": 0, "other": 0, "proxies_as_runs": false, "left_out": {}}, {...}], "warnings": [],
 "groups": [{"id": 0, "runs": [{"file": 0, "guid": "...", "class": "IfcPipeSegment", "name": "...", "storey": "Level 1", "system": "HW"}],
   "size": {"diameter": 0.1}, "findings": [0],
   "moves": [{"dir": "down", "way": [0, 0, -1], "by": 0.17, "openings": 0},
             {"dir": "up", "way": [0, 0, 1], "by": 0.3, "stopped_by": {"file": 1, "class": "IfcSlab", "name": "..."}}]}],
 "findings": [{"kind": "structure", "group": 0, "a": {...}, "b": {...}, "guids": ["...", "..."], "at": [1, 0, 2.7],
   "depth": 0.15, "inside": false, "zone": [0.2, 0.1, 0.1], "size": {"diameter": 0.1},
   "place": {"length": 6, "from_end": 3, "height": 0.4, "width": 0.2, "from_bottom": 0.1}, "msg": "..."}]}
```

| `kind` | A run against |
|---|---|
| `structure` | a beam, a column, a member, a plate, a footing, a pile |
| `walls` | a wall or a slab where it has no opening for the run |
| `runs` | a run that it is not joined to |
| `other` | a door, a window, a stair, a railing |

* `a` is always the run. Of two runs that meet one yields, and it is `a`: a drain that falls by its slope yields to nobody, a
  duct to it alone, a pipe under pressure to both, a tray or a cable to all of them; of two alike the thinner one. `depth` is the shortest way out of this one body, in metres, `null` when it is 3 m or more; `at`
  the middle of the place, `zone` its size. The deepest come first.
* What only touches is no finding: when a shift of `tolerance` (5 mm) in one of the ways that the two bodies look parts
  them, they lie side by side. The tolerance is not a depth: a pipe through a web of 6 mm is a finding.
* An opening is cut out before the check. A pipe and its fitting, two ducts that meet end to end, a pipe and its insulation
  are one run and no finding.
* `clearance` (metres, 0): runs that are nearer than this are told too, with `gap` in place of `depth`; `near` counts them.
* `groups`: the straight pieces of one line with their fittings are one thing to move. `moves` are its shifts down, up and
  to both sides that free it of everything around it, other runs too, up to `reach` (1 m), with 20 mm left to every side
  and in steps of 10 mm, the shortest first. Where a slab, a ceiling or a wall along the run is in the way, or nothing is
  free within the reach, there is `stopped_by`. `openings`: walls that the run goes through at its new place, which need an
  opening there. To make a shift: `move` one piece of the run by `way` × `by` with `"drag_runs": true`, and what is joined to it
  follows. `"moves": false` leaves the shifts out.
* `place`: where in the beam the run passes, from its lower face and from its nearer end, for whoever calculates the opening.
  A column has `section` and `from_bottom`, the height over its foot.
* `proxies`: `IfcBuildingElementProxy` count as runs. Without the parameter they do when a second model is given and the
  model has no other runs; `left_out` counts those that were passed over, and the elements that both files hold.
* `warnings`: `no_runs`, `nothing_built`, `models_apart` (the two models do not stand at the same place).
* A finding that a note names both elements of has `note: {guid, status}`. A closed note says that somebody looked at it and
  it is meant to be so.

### Requirements (IDS)

`ids_check` holds a model against a file of requirements: the Information Delivery Specification of buildingSMART, version
1.0. `text` is the content of the file, or `ids` names it: a name of the API directory (`"handover.ids"`), `{"file"}` or `{"path"}`.

```json
{"op": "ids_check", "session": 1, "ids": "handover.ids"}
```

```json
{"status": "fail", "schema": "IFC4", "info": {"title": "Handover", "author": "client@example.com", ...}, "problems": [],
 "counts": {"specs": 1, "passed": 0, "failed": 1, "invalid": 0, "not_applicable": 0, "elements": 3, "elements_failed": 2, "checks": 3, "checks_failed": 2},
 "specs": [{"index": 0, "name": "Walls", "status": "fail", "occurs": "required", "applicable": 3, "passed": 1, "failed": 2, "applies": [...], "problems": [],
   "requirements": [{"index": 0, "cardinality": "required", "wants": {"kind": "property", "set": {"is": "Pset_WallCommon"}, "name": {"is": "FireRating"}, "value": {"one_of": ["REI 60", "REI 120"]}},
     "passed": 1, "failed": 2,
     "groups": [{"reason": "property_value", "args": ["Pset_WallCommon", "FireRating"], "found": "F90", "msg": "...", "n": 2, "items": [{"id": 88, "guid": "...", "entity": "IfcWall", "name": "...", "storey": "Level 1"}, ...],
       "fix": {"action": "set_prop", "params": {"pset": "Pset_WallCommon", "name": "FireRating", "type": "IFCLABEL"}, "values": ["REI 60", "REI 120"], "kind": "text", "unit": null}}]}]}]}
```

* `status` of a specification: `pass`, `fail`, `not_applicable` (the model has none of what it is about, and need not have),
  `invalid` (it asks for what no model can have: a class that does not exist, a number written with a comma). `problems` say
  what is wrong in the file, with the `line` of it.
* All six kinds of requirements: class, attribute, property, classification, material, part of a whole; with values given
  as one value, a list, bounds, a length or a pattern of XML Schema. Values with a unit are compared in SI, as the standard says.
* `groups` put together the elements that fail for one reason. `reason` is a word for a program, `msg` one for a person.
* `fix`: the edit that gives them what is asked for: `action` and `params` for `edit` or `edit_batch`, to which `value` is
  added: one of `values` (already in the unit of the model), or your own when it is empty; `unit: {si, factor}` turns a value
  in SI into that of the model. There is no `fix` where no edit of the app does it.
* `only`: the indexes of the specifications to check. `limit`: elements told per group (200); `n` counts them all.

The 334 cases of the standard (`tests/data/ids_cases`) come out as they are named.

### Loads of a house

SIKKATU writes `NAME.loads.json` beside `NAME.ifc` (format `sikkatu-loads`, versions 1 and 2): every load on every part of the frame,
the way of the weight from the roof down to the piles, and how much goes through each part, by load cases. The app finds the
file by its name; an edited copy (`NAME.edited.ifc`, `NAME.edited-2.ifc`) has the loads of the house it was made from. `with`
gives another file for as long as the session is open: `{"file"}`, `{"path"}`, or `{"text", "name"}`. Nothing is reckoned
anew: a combination, or cases that are switched off, are a factor for each case, and a number is `sum of kn[i] * factors[i]`.
Version 2 has cases that stand in the place of another one: snow that lies on one side of the roof has `instead_of`, the id
of the even snow. Such cases never act together: a sum takes one of them, factors that take two are refused
(`loads_cases_apart`, `results_cases_apart`, both ids in `details.cases`).

```json
{"op": "loads", "session": 1}
```

```json
{"file": "house.loads.json", "model": "same", "adds_up": true, "missing": [], "skipped": 0, "house_t": 332.5, "total_kn": 3497.6, "at_piles_kn": 3497.52,
 "cases": [{"id": "lc-1", "name": "...", "permanent": true, "total_kn": 2459.5, "gamma_f": 1.1, "source": "...", "color": "#257de0", "values": [...]}, ...],
 "combinations": [{"id": "cmb-1", "name": "...", "state": "ULS", "duration": "full", "factors": [1.1, 1.3, 1.3, 1.3, 1.17], "total_kn": 4046.3}, ...],
 "parts": [{"key": "base"}, {"key": "31OAG8P7A7aetN5NoOjYHc", "name": "Level 2", "z": 3.1}, {"key": "roof"}], "kinds": [{"kind": "column", "count": 19}, ...],
 "columns": [{"guid": "...", "axes": "1/A", "kn": [38.36, 23.62, 7.33, 4.86, 2.58], ...}, ...], "piles": [{"guid": "...", "kn": [...], "allow_kn": 214.0, ...}, ...]}
```

* `model`: `same`, the hash in the file is that of this model; `changed`, it was edited since it was opened; `other`, the loads
  are of another version of it: numbers and places may not match. `missing`: parts of the file that the model does not have.
  `adds_up`: all that lies on the house comes out at its piles (`null`: there are none). `skipped`: loads of a kind that this
  version does not know.
* `axes` say where a part is: a column and what is under it `3/B`, a beam `2/A–B`, a slab `1–3/A–B`. The piles of one cap have the
  same ones: tell them apart by the number in `name` (`pil-17`). A file of before has them for the columns only, and no `name` of
  its combinations; its loads are put on their storeys by height, those of a newer file by their field `storey`.
* `run`: the calculation that the piles are of (`null`: they are reckoned by levers, as the columns, beams and slabs always are). A pile
  then has `most_kn`, the largest load that it can get, with the people there where it is worst for it. Its `share` of `allow_kn` is of
  that, and is the same as in the results; without `most_kn`, or with some of the `cases` alone, it is of what the cases add up to.
* When there is no file, the refusal tells why if SIKKATU does (`manifest.json` beside the model): `loads_left_out` and
  `results_left_out` have its words in `msg` and its `code` in `details`, `results_not_run` is a house that was not calculated yet;
  `loads_missing` and `results_missing` say no more than that.
* `of`: a GlobalId: what one part carries (`kn`, `by_case`), what `lies` on it, what `comes` to it and what it hands on (`goes`);
  of a pile also `allow_kn` and `share`. What is no part of the frame and lies on it (a wall, a stair, the roof, a room, a water
  tank) answers with `gives: true`: `kn`, `by_case` and `lies` are then what it puts on the frame, `goes` who takes it, `values` what
  that is made of; `says` is the word of the file for a heavy thing (`water tank`), which the model knows as `thg-1`.
* `load`: the place of a load (first those of `loads` in the file, behind them its `surfaces`): how much it is, `from` what, `on`
  what, the numbers it is made of with their sources, and all that lies in the same place with it (`here`, `here_all`: kPa or
  kN/m).
* `design`, where the file has one: how the bars of the house were chosen, `{run, kg, stock: [metres], steel: [{grade, class}], kinds: [{what,
  name}], mistakes}`. `mistakes` is the worst mistake of those who build for each part, the most delicate part first: `{guid, class, name,
  mark, axes, storey, mistake, carries, text, watch}`; `carries` is how many times all the loads the part still carries, under one it
  falls. `of` has all `mistakes` of one part. `lang` is the language of `text` and `name`; without it that of the file. `stock` and
  `steel` go into `rebar_schedule`, `rebar_check` and `model_check` by themselves.
* `mode` asks for a picture, and the reply tells what is in it: `labels` (`at` in metres, `text`, and the number as `kn`, `share`,
  `kpa` or `kn_m`), `sums` by load cases in kN, `factors`.

| `mode` | |
|---|---|
| `bear` | who carries how much: the parts of one `kind` (`column`, `beam`, `slab`, `footing`, `pile`) in the colours of a scale. Piles by the part of what they may carry, without the factors of a combination: they are in what a pile may carry |
| `loads` | what lies where: a layer on a slab and a fence on a beam as high as they are heavy (0.16 m for 1 kPa, 0.055 m for 1 kN/m), an arrow for a force. `storey`: a storey by name or GlobalId, `base` or `roof`. The weight of columns and piles along their height is in the sums of the whole house and is not drawn |
| `way` | where every tonne goes: streams from slab to beam, column and pile, as thick as the root of the weight in them |

`cases` lists the load cases that are on (all of them), `combination` is an id of the file, `unit` is `"t"` (kg/m², kg/m with it) or
`"kN"`, `walls: false` leaves out the walls. The same fields go into `view` and `show`: `{"op": "view", "loads": {"mode": "loads",
"storey": "Level 2"}}` is a picture for a report, with its legend in the language of the file, and `show` with `loads` opens the
screen of the loads in the app. `"loads": "way"` is short for `{"mode": "way"}`. Colours, `filter.pale_guids` and the legend are then
those of the loads; the camera, `size`, `section` and what is hidden are those of the request. The view of the app takes the same
layer as triangles: `"bundle": true` (binary) answers with the reply and with `SKLY` (`Layer::bytes` in `layer.rs`).

### Results of a calculation

SIKKATU writes `NAME.results.json` beside `NAME.ifc` (format `sikkatu-model-results`, versions 1 and 2): what has been compared with a
limit, the forces along the columns and beams, the moments of the slabs, what the piles answer with, and how far everything
moves. The file is found, given with `with` and held against the model as the loads are. The calculation is linear: a number
under a combination is `sum of cases[i][j] * factors[i]`. At worst for strength (`most`, `least`) the people stand on those slabs
where they do the most harm; no sum of the cases gives that, it stands in the file.

```json
{"op": "results", "session": 1}
```

```json
{"file": "house.results.json", "model": "same", "missing": [], "run": "...", "summary": [{"text": "...", "on": "...", "bad": false}, ...], "notes": ["...", "..."], "elements": 108, "unchecked": 20, "most": {"pile": 1.04, "sag": 0.283},
 "checks": [{"guid": "...", "class": "IfcPile", "name": "pil-1", "axes": "1/A", "storey": "base", "what": "pile", "check": "...", "value": 184.08, "limit": 177.0, "unit": "kN", "share": 1.04, "at": [3.0, 4.0, -0.45]}, ...],
 "shape_by": "cmb-4", "combinations": [{"id": "cmb-1", "name": "...", ...}, ...], "cases": [{"id": "lc-1", "name": "..."}, ...],
 "parts": [{"key": "base", "bars": 0, "slabs": 1}, ...], "what": ["moment", "shear", "axial", "moment_x", "moment_y", "moment_xy"], "columns": 19, "beams": 58, "slabs": 12, "piles": 19}
```

* `summary`: what the calculation shows, in the sentences of the file, the most important first; `on` is the part that one is about,
  `bad`: something is not right there. Tell them as they are.
* **`notes` say what these numbers do not: pass them on with every number and picture**, as they are. A part without `checks`
  (`unchecked` counts them) has not been compared with anything, which is not the same as good.
* `checks`: the nearest to its limit first; `share` is `value / limit`. A sag is held against its span (`span_mm`) under
  that `combination` of what acts long which is the worst for it; `null`: the file does not say which, so do not name one. A pile has
  none: it is held against all the loads without factors. `shape_by` is what `shape` stands under when nothing is asked for: the
  heaviest combination for deflections of what acts long.
* `all: true` adds a `table`: every bar and slab with the ends of its forces, every pile with its forces by load cases.
* `of`: a GlobalId: the `checks` of one part, its `forces` (a column has two moments, `axis` tells along which each is) or `moments`,
  each with `least` and `most`, and with `now` when a combination or cases are given; of a pile `kn`, `by_case`, `down_mm`. `at` (a
  place of a bar) and `cell` (of a slab) add `here`: the same at this place alone, and how far it moves (`moved_mm`: along X, along Y, up).
  Numbers are kN, kN·m, and kN·m on a metre of a slab.
* A support is a point in the calculation: on the axis of a column and over a pile a number grows without end as the net gets finer,
  and norms take the force at the face of the support. So `least` and `most` of a part are those between the faces, and `peaks` are its
  largest numbers above and below zero, each with its place `at` and the `combination` that it stands under. `here.counts` is
  `false` for a place inside a support or over it: its numbers say nothing. A file of before without `free_mm`, `over` and
  `peaks` has no faces: every number of it counts.
* `mode` asks for a picture, and the reply tells what is in it: `labels`, `items` (what each thing of the layer is: `guid` with `at` or
  `cell`), `most` with its `unit`, `combination` (an id or `worst`), `factors`, `scale`, `notes`, and
  `aside`, the colour of what lies on the supports: pale stretches of the diagrams, grey cells of the slabs. That is not in the scale.

| `mode` | |
|---|---|
| `used` | each part by the largest share of its limit that it has used; what has not been checked is pale |
| `shape` | slabs, beams and columns where they go, `times` larger (as fits the house), coloured by how far down. Without a `combination`, under `shape_by`, and the numbers are the largest sags between supports, from `checks`; under another one the numbers say how far each slab goes down with the house (`labels_are`: `sag`, `down`) |
| `bars` | a fence along each bar on the side that the file says: of a `moment` the side that is stretched. `what`: `moment`, `shear`, `axial` (below zero: pressed), `twist`; `kind`: `all`, `beam` (grade beams with them), `column`; the largest is `high` metres (1.25). Without a `combination`, at worst: the area between the axis and each end |
| `slabs` | the moments of the slabs, `what`: `moment_x`, `moment_y`, `moment_xy`. At worst there are two maps, `side`: `bottom` and `top`, whichever is stretched; under a combination one, with nothing in the middle of its scale |
| `mistakes` | what each part still carries after a mistake of those who build, by colours with borders at 1, 1.2, 1.5 and 2 times the loads. `what`: `all` (the worst of each part), `bar`, `bottom`, `top`, `ties` (stirrups twice as far apart), `trodden` (upper bars trodden down), `concrete` (weaker than was ordered), `pile` (100 mm aside). A file without `design.parts` is refused with `results_no_mistakes` |

`cases`, `combination`, `storey`, `unit` and `walls` are those of the loads (`combination: "worst"` is the same as none; the walls are left out
unless `walls: true`). One scale goes for the whole house, whatever storey is shown. The same fields go into `view` and `show`:
`{"op": "view", "results": {"mode": "bars", "what": "moment", "kind": "beam", "storey": "Level 2"}}` is a picture for a report with the notes on it,
and `show` with `results` opens the screen of the results in the app.

Without `run` in the loads, the numbers of the piles differ a little from those there. SIKKATU reckons both: for the loads it shares the weight out by levers, for
the results it calculates the whole frame by its stiffness, which is more exact. The sum at the piles is the same.

### Two versions

`compare` answers what a document has that an older version of it had not. The session of the request is the newer one.

```json
{"op": "compare", "session": 2, "with": {"session": 1}}
```

```json
{"format": "ifc", "same": false, "total": 1, "renumbered": 0, "tolerance": 0.0005,
 "totals": {"added": 1, "removed": 1, "changed": 7, "unchanged": 210},
 "changes": [{"kind": "changed", "guid": "...", "class": "IfcWall", "name": "wal-15", "storey": "Этаж 1", "box": [[...], [...]],
   "what": [{"field": "moved", "by": [0, 0.2, 0], "distance": 0.2}, {"field": "length", "old": 3.3, "new": 3.55}],
   "with": [{"kind": "changed", "class": "IfcDoor", "name": "opn-2", "what": [...]}, {"kind": "removed", "class": "IfcWall", "name": "wal-2"}]},
  {"kind": "changed", "class": "IfcReinforcingBar", "name": "Slab 2", "host": "2aB...", "what": [{"field": "bars", "diameter": 0.012, "old": 42, "new": 48}], "bars": [...]}]}
```

One edit is one entry. Under `with` stands what followed from it: what moved by the same way; doors and windows of a moved
wall; walls, lines and dimensions of which only an end moved; rooms, slabs and coverings beside it with another outline; a
wall cut in two or joined into one; the parts of a whole. The same change of many objects (one property, one layer, the
content of a block) is one entry too. `totals` count the objects themselves. `box` is where it is, in both versions
together: metres of the world for a model, `[[x0, y0], [x1, y1]]` in drawing units for a drawing.

A drawing also says the `units` it counts in.

`kind` is `added`, `removed` or `changed`. Every entry of `what` has a `field` and mostly `old` and `new`:

| `field` | Of | Meaning |
|---|---|---|
| `moved` | both | `by` (a vector) and `distance`; metres or drawing units |
| `turned` | both | `degrees`, counter-clockwise from above |
| `length`, `width`, `thickness`, `height` | both | a size along the axes the element had; `height` of a text is that of its letters |
| `radius` | drawing | of a circle or an arc |
| `shape` | both | another shape in the same box, or one that has no single size |
| `attribute`, `property`, `quantity` | model | with `name` and `set`; quantities of an element whose body changed are left out, except the area of a room |
| `class`, `type`, `material`, `storey` | model | |
| `bars`, `bars_changed` | model | bars of a `diameter` in the concrete that the entry names (`host`), `old` and `new` count them; `bars_changed`: `count` of them are elsewhere or of another shape. The entry has no `guid` of its own, the bars themselves are in `bars` |
| `text`, `layer`, `color`, `linetype`, `linetype_scale`, `lineweight`, `block` | drawing | what the object says of itself |
| `scale`, `view` | drawing | of a viewport of a sheet |
| `redrawn` | drawing | `added` and `removed` objects in one place, all of them in `with`: the entry has no object of its own |
| `units`, `color`, `ltype`, `off`, `frozen` | drawing | of the drawing (`type` `DRAWING`) and of its layers (`type` `LAYER`) |

An element of a model is known by its `GlobalId`, else by the same body in the same place, else by a class and a name that
only one is left with. An object of a drawing is known by its handle as long as most handles of the two files stand for the
same objects; a program that writes the whole drawing anew gives them out again, and then it is known by its place, by the
`GlobalId` in its XDATA `SKT`, or by its shape a little way off. `renumbered` counts what was found so, `old_guid` or `old_h`
name the number it had. What is drawn is compared and not how the file says it: a DWG and the DXF of it are the same.
A sheet is compared by its own objects (`layout` names it); what its viewports show is the model.

### Edit, undo, history

An edit is `{target, action, params}`. `target` is a **GlobalId** (IFC) or a **handle** in hexadecimal as the
`scene` shows it (drawing; for something inside a block use the handle of the `INSERT`). Edits change the session
in memory; **nothing reaches a file until `save`**. The reply of every edit tells what changed.

| `op` | Parameters | Reply |
|---|---|---|
| `edit` | `target`, `action`, `params`, `validate` (default `true`), `dry_run`?, `check`?, `allow_empty`?, `request_id`? | `{applied, changed, created, deleted, rev, unsaved, validate?, warning_level?, checks?}` and what the action reports |
| `add` | `type`, `layer?`, `params` | a new entity (drawing): `{h, created, layer, type, rev, unsaved}`; see *Drawing actions* below. The same as `edit` with `action: "add"` and `params: {type, layer?, geom}` | no | yes |
| `add_note` | `text`, `title?`, `author?`, `guids?`, `camera?`, `snapshot?`; on a drawing `at`, `sheet?`, `shapes?`, `handles?`; on either `assigned?`, `due?`, `priority?`, `labels?`, `status?`, `photos?`, `voice?`, `seconds?` | C19: a note on elements or on a place of a drawing (BCF 2.1 beside the file): `{note, total, file, stamp}`; see *Notes on a drawing* |
| `edit_note` | `guid`, and what is to change of `title`, `text`, `assigned`, `due`, `priority`, `labels` (a list, in place of those that are there), `status` (`open`, `resolved`), `at`, `sheet`, `shapes`; `comment?` adds an answer, `photos?` and `voice?` add files, `remove?` names files to take away; `author?` | `{note, total, file, stamp}` |
| `site_answer` | `guid`, `check`, `answer` (`ok`, `wrong`, `none`), `text?`, `photos?`, `voice?`, `seconds?`, `author?`, `lang?` | what was found by a check of `site`: a note of the elements with the label `site-check:CHECK:STAMP`, closed when it is right and open when it is not; `none` takes it away. An answer again changes the same note. The reply is that of `site` with the `guid`, and the `note` |
| `note_file` | `guid`, `name`, `path` (or `file` together with `session`) | writes a photograph or a recording of a note to a file: `{name, bytes, path}` |
| `notes_copy` | `version?` (`2.1`, `3.0`), `path` (or `file` together with `session`) | writes a copy of the notes as BCF 2.1 or BCF 3.0 for a program that wants that one: `{path, total, version}` |
| `resolve_note`, `delete_note` | `guid` (of the note), `author?` | C19: closes a note, or takes it away: `{guid, done, total}` |
| `edit_batch` | `edits: [{target, action, params}, ...]` (at most 1000), `atomic` (default `true`), `validate`, `dry_run`?, `check`?, `allow_empty`?, `request_id`? | the same, plus `results: [{ok, ...}]`, one per edit |
| `undo` | | `{rev, undone, changed, created, deleted, unsaved, can_undo, can_redo}` |
| `redo` | | the same with `redone` |
| `history` | | `{rev, unsaved, can_undo, can_redo, entries:[{rev, action, target, params, at, ts}], redo:[...], limits:{steps, bytes}}` |

* Every applied edit or batch gives `rev` the next number that the session has not had yet; `undo` and `redo` go back
  and forth between the numbers of their states. So a number stands for one state only: after 1, 2 and an `undo` (1)
  the next edit is 3. To see whether something changed, look whether `rev` is another one, not whether it is larger. A
  batch is one step. A new edit throws away what could be redone.
* The history keeps **20 steps** and about **200 MB**. A step keeps what the edit replaced, not a copy of the document:
  the objects that a drawing had before the step and the list of all its objects (about 60 bytes for each, so some 10 MB
  a step for a drawing of 170 000 objects), the lines of the file for an IFC model. A session that was edited is never
  closed to make room for another one: close it yourself.
* `atomic: true` (the default of `edit_batch`): the first refused edit undoes the whole batch and the answer is
  `edit_failed` with `error.index`. With `atomic: false` the edits that worked stay and `results` says which did not.
  A single `edit` is all or nothing as well.
* Every edit is read before the first one runs: an unknown action or a missing parameter is `bad_args` and
  nothing has changed. An unknown `action` is `bad_args`.
* **Validate after an edit (IFC):** the model is checked before the first edit of a session and after each
  edit; `validate` is `{errors, warnings, new_errors, new_warnings, new, new_truncated}` where `new` lists only
  the findings the edit **added** (the ones the file already had do not count). A batch (`atomic`) that adds an
  error is undone with `edit_failed`; a single `edit` is kept and answers `warning_level: "error"`. The check of a
  large model takes seconds (measured in a debug build on a PC: one check takes about 1 s for the FZK house and 10 s for the 18 MB Duplex MEP model; the first edit of a session makes two checks, later ones one): pass `"validate": false`
  for a series of edits and call `validate` once at the end.

**For agents (stage C18).**

* **Dry run** (`"dry_run": true` on `edit`, `edit_batch`, and `apply_texts` of an IFC model): the edit is made, checked
  and answered in full, then everything goes back. `rev`, the undo and redo history, the journal of the passport and
  the model stay as they were (a save after it writes the same bytes); the reply has `"dry_run": true` and lists the
  GlobalIds the edit would make (they do not exist afterwards). A refusal is the same refusal as without `dry_run`.
  This is how a screen draws a preview with the same code that writes the model. An IFC dry run copies the model in
  memory for its duration.
* `check` with `"rebar_check"` (by name, `true` leaves it out): `checks.rebar_check` has what is wrong with the bars of the
  elements that the edit changed and was not before.
* **`check`** (`true`, `"mep_check"` or `["mep_check"]`): the reply has `checks.mep_check` with the counts of the model
  after the edit and `new`, the findings that the edit added (`new_errors` counts the errors among them). With
  `dry_run` it tells whether a change would break a network before it is made.
* **`allow_empty`**: an edit or a batch that would leave an IFC model with no element (`IfcElement`, openings not
  counted) or no storey, where there were some, is refused with `model_wipe` and nothing changes; `"allow_empty":
  true` lets it through. To start again, `new_ifc` makes an empty model. (The app's own screen passes it: the person
  there deletes on purpose and has undo.)
* **`request_id`** (a text of 1..200 characters, unique per request of the agent): the same `request_id` again in the
  same session does not edit again; the reply is the one of the first time, with `"replayed": true`. The last 100
  replies of a session are kept; refused requests and dry runs are not kept (they run again). The same `request_id`
  with another request is `request_id_reused`. Repeat a request with its `request_id` after a lost connection.

**IFC actions** (lengths in metres, angles in degrees):

| `action` | `params` | What it does |
|---|---|---|
| `set_attr` | `name`, `value` | sets an attribute of the element by its declared type (text, number, boolean, enumeration; an enumeration value is checked against the schema). Attributes that refer to other entities and `GlobalId` are refused |
| `set_prop` | `pset`, `name`, `value`, `type`? | sets a property in a property set (made if missing); the type of the value follows the JSON value (`IFCLABEL`, `IFCBOOLEAN`, `IFCINTEGER`, `IFCREAL`) or `type` (for example `IFCLENGTHMEASURE`); `value: null` removes it |
| `number_rebar` | none (no `target`) | every position of the reinforcement gets its number written into the model (`SKT_Rebar.Position` of its bars) and keeps it whatever happens to the others; `SKT_Rebar.LastPosition` of the project remembers the highest one, so none is given twice. A number that now stands on several shapes stays with the most common one. The reply: `positions`, `numbered` (how many are new), `last` |
| `set_prop_batch` | `items:[{target, pset, name, value, type?}, ...]` (no `target` of its own) | many `set_prop` in one go: the library reads the model once for the whole call, so a thousand values cost one reading (`set_prop` costs one each). Values are set, never removed. An item that the library refuses (a set of the standard catalog, say) is left out and the rest are still written; the reply has `applied` and `failed:[{index, msg}]` |
| `move` | `dx`, `dy`, `dz` | moves the element in the world frame; what is placed relative to it moves with it. A placement that several products share is copied first |
| `rotate` | `deg`, `about`? `[x,y]` | turns it counter-clockwise (seen from above) about the vertical through `about` (default: the origin of the element) |
| `delete` | | removes the element with what only exists for it: the openings of a wall, the opening of a window, the parts of an aggregate, relationships left empty, property sets nobody else uses. Types, materials, units and the owner history stay. The doors and windows that stood in the openings of a deleted wall stay too (a wall delete is a wall delete); the reply lists their GlobalIds as `orphaned_fillings` so they can be deleted next. Spatial structure (site, building, storey, space) and the project are refused |
| `retype` | `type_guid` | gives the element another type (`IfcRelDefinesByType`) |
| `assign_storey` | `storey_guid` | puts the element on another storey (`IfcRelContainedInSpatialStructure`); the placement is **not** changed |
| `add_storey` | `name`, `elevation`, `building`? | a new `IfcBuildingStorey` (no `target`) |
| `add_wall` | `start:[x,y]`, `end:[x,y]`, `thickness` or `layers:[{material, thickness, ventilated?}]` or `type` (a wall type of `palette`, built-in or one's own), `height`, `justify`? (`axis`, `left`, `right`), `lang`? (`en`, `ru`, `zh`, `es`, `th`: the names of palette materials), `layers_name`?, `z`?, `name`?, `storey`? | stage C14: a straight wall in world coordinates (no `target`); `storey` is a GlobalId, default the first storey. The line drawn is its `Axis`; `justify` says whether it is the middle (default), the left face or the right face (seen from start to end). With `layers` or `type` the wall gets `IfcMaterialLayerSet` and `IfcMaterialLayerSetUsage` (layers from the right face to the left: for an outer wall drawn counter-clockwise round the house, from the outside in), its thickness their sum. A layer's `material` is an id of `palette.materials` (written under its name in `lang`) or any name of one's own (written as it is; one `IfcMaterial` per name in the model); `thickness` is metres (or a text with its unit, `"160 мм"`), above 0 and up to 2; `ventilated: true` (and every layer of a ventilated material such as `air_gap`) writes `IsVentilated`. An unknown type is `wall_type_unknown`. `SKT_Wall` keeps `Thickness`, `Height`, `Justify`, `Offset`. After every edit that makes, moves or deletes such walls the joins are made again in the same step: an end within 80 mm of another wall's end or line goes onto it, corners are mitred (nearly in line: a butt joint), an end on the middle of another wall stops at its face, `IfcRelConnectsPathElements` says which (`ATSTART`, `ATEND`, `ATPATH`); the reply has `joins`. Two walls crossing in their middles are not cut: the reply names them in `crossing:[{wall, at}]`. Walls of other programs are not rebuilt |
| `set_wall_layers` | `layers` or `type` (as `add_wall`) or `thickness` (one thickness, no layers), `justify`?, `lang`? | `target` is a wall made by SikkatuCAD: its build-up changes, the drawn line stays. The old `IfcMaterialLayerSet` goes (a set shared with another wall stays with it), `SKT_Wall` gets the new `Thickness` and `Offset`, the body and the joins are made again in the same step, and the openings for runs through it are made again for the new thickness (`resized`, `penetrations_remade`). A wall of another program: `not_supported_for_format` |
| `resize` | `thickness` of what lies; `width`, `depth` of a column, a pile, a beam; `keep`?, `all`?, `neighbours`?, `bars`? | `target` is a slab, a footing, a column, a pile or a beam whose body is one outline pushed along a direction (a rectangle, a circle; for `thickness` and the height of a beam any outline): see `element_sizes`. `keep`: `top` (default), `bottom`, `middle`; of a column `axis` (default), `x-`, `x+`, `y-`, `y+` or two of them (`x-y+`), the faces that stay. `all`: `true` changes every element that has the size from the same place, `false` gives this one a shape, a profile and layers of its own, `"alike"` takes every element of its kind with the same size, wherever it has it from; without it an element that shares its size is refused (`size_is_shared`, `details.count`). The profile and the layers of the material, the openings, the box and the numbers in the sets of the element that told the old size go with it. Bars go with the nearer face, ties get their new length (`bars: false` leaves them). Neighbours stay; `neighbours: "follow"` ends the walls and columns at the new face that ended at the old one. Reply: `sizes: [{name, before, after}]`, `count`, `elements`, `concrete_m3: {before, after}`, `bars: {moved, remade, left, kg: {before, after}}`, `openings: {fitted, left}`, `neighbours: {count, followed, list: [{guid, name, kind, by, now}]}` (`now`: `overlap`, `gap`, `follows`; `by` in metres), `old_size_in?` (properties that other elements hold too) |
| `set_concrete` | `class` (`B30`, `C25/30`), `name`?, `all`? | `target` is cast: a wall, a slab, a footing, a column, a pile, a beam, a stair. The class goes into the description of its `IfcMaterial` and into `Pset_ConcreteElementGeneral.StrengthClass`, `name` into its name; without `name` the class in the old name is replaced, and a name that tells the strength in another way (`fc' 240 ksc`) is refused with `name_needed`. `all`: `true` for every element of that material, `false` for this one, which gets a material of its own inside of its profile and layers; without it a shared material is refused (`concrete_is_shared`). Reply: `concrete: {name: {before, after}, class: {before, after}}`, `count`, `elements`, `old_strength_in?` |
| `lay_rebar` | `rule`?, `all`?, `replace`?, `remove`? | `target` is a slab, a wall, an upright column, a level beam, a footing or a stair of concrete. Lays its bars by a rule, writes the rule into the element (`SKT_Rebar.Rule`) and lays them again after every edit that changes the concrete or a neighbour that they went by, in the same step. `rule`: only the numbers that differ from `rebar_rule`, in millimetres. Slab: `bottom`, `top` `{d_mm, step_mm}` (`null`: no such net), `under_mm`, `over_mm`, `side_mm` (concrete over the bars), `edges` (U-bars round the edges and the openings), `columns` `{d_mm, step_mm, reach_mm, with}` (additional bars over the columns, between those of the net and in its layers; `true`: as the net beside them, `null`: none; `reach_mm` `null`: 0.3 of the clear span, ACI 318-19, 8.7.4.1.3; `with`: `top` or `bottom`, for a raft the lower net is pulled). Wall: `nets` (1, 2), `upright`, `level`, `cover_mm`, `edges`. Column: `bars {n, d_mm}`, `ties {d_mm, step_mm, dense_mm}`, `cover_mm`. Beam, with those that go on in one line: `top`, `bottom`, `supports`, `spans` `{n, d_mm}`, `ties {d_mm, near_mm, between_mm}`, `side_d_mm`, `over_mm`, `under_mm`, `beside_mm`. Footing: `bars {d_mm, step_mm}`, `up_mm`, `rings`, `ring_d_mm`, `cover_mm`. Stair: `bottom`, `top` (`null`: none) and `cross` `{d_mm, step_mm}`, `ends_pct` (how far the upper bars go from each end, a share of the length on the plan; 50 and more: all the way), `under_mm`, `over_mm`, `side_mm`; the bars follow the underside of the flight and of the landings that are poured with it, cross where the pulled side turns inwards and are tied into the slabs beside. A stair that turns over landings, in one body or in several, has its bars in every flight; in the landing that two flights have in common those of the one lie over those of the other. All of them: `steel`, `tie_steel`, `stock_m` (the longest bar that is sold). The end of a wall that meets another one is tied into it by U-bars that go to its far side. `all: true`: every element with the same sizes. `replace: true` takes out bars that somebody else laid there; without it they are refused with `bars_there`. `remove: true` takes the bars and the rule away. Bars that a person moved are held where they are, one that was deleted does not come back. Reply: `rebar: {elements, laid, kept, changed, created, deleted, frozen, stuck, kg: {before, after}, into: [{guid, name, bars, reach}], amounts: [{what, was?, now, unit, weaker?}], rule, strength: "not_checked"}`; `stuck`: bars that found no free place; `into`: the neighbours in which bars end that go on out of the element, how many of them and how far, in metres. After any other edit `rebar` tells the same of the bars that lay down again. Refused: `kind_not_laid`, `stair_not_straight`, `stair_thin`, `not_of_concrete`, `concrete_in_part`, `sikkatu_lays` (SIKKATU lays the bars of its houses itself), `body_open`, `section_changes`, `section_not_simple`, `wall_leans`, `openings_not_cut`, `bars_too_thick`, `bars_do_not_fit`, `rule_field`, `rule_value` |
| `freeze_rebar` | `on`? (`true`) | `target` is a bar that `lay_rebar` laid, or an element: this bar, or all of its bars, stay where they are whatever becomes of the rule and the concrete, and no other bar is laid in their place. `on: false` gives them back: they lie by the rule again. Reply: `rebar: {frozen, released}` |
| `add_joint` | `at` `[x, y]` or `[x, y, z]` (world metres), `turn?`, `exact?`, `other_first?`, `name?` | `target` is a slab, a raft, a beam, a grade beam or a wall that is cast on the site. An upright construction joint near to that place: across the longer side of a slab (`turn`: along it), across a beam or a wall. It goes through all that is poured with the element, through a wall alone. It stands only where SP 70.13330.2012, 5.3.12 has it: in the middle third of the span of every beam that it crosses, between beams along it in the two middle quarters of the span of the slab, along the shorter side of a flat slab, and at least 1.5 m from the next joint; asked for elsewhere it moves to the nearest such place (4 m at most) and says so, with `exact` it is refused with that place in `fix`. The side that the normal looks away from is poured first, with `other_first` the other one. Bars that `lay_rebar` laid are laid anew: what is poured first stands out by a lap, every second bar by 2.3 laps, the bars of the other side begin beside them; bars of beams and those of other programs go through in one piece. Later edits of the concrete carry the joint along. Written as an `IfcVirtualElement` (`ObjectType` `CONSTRUCTION_JOINT`, set `SKT_Joint`), a thin red plate in the views. Reply: `joint: {guid, name, at, normal, long, cuts, moved?, why?: {reason, details}}`. Refused: `joint_in_beam`, `joint_along_beam`, `joint_near_support`, `joint_in_footing`, `joint_near_joint`, `joint_long_side`, `joint_beside`, `joint_by_itself` (a column, a pile, a footing, a stair), `joint_not_here`. A joint is deleted and not moved (`joint_stays`) |
| `swap_joint` | | `target` is a construction joint: what was poured after it is poured first, and the bars are laid for that |
| `write_pours` | | no `target`. The pours of `pours` as groups for other programs, which have nothing else in IFC to read them from: an `IfcGroup` each (`Pour 4`, `ObjectType` `CONCRETE_POUR`) with its elements and a set `SKT_Pour` (`Number`, `ConcreteM3`, `After`). Those that were written before go; `written.same` of `pours` tells whether they still hold |
| `add_embed` | `at` `[x, y, z]` (world metres), `face?` (where the concrete looks there, `[x, y, z]`), `plate?` `[along, up, thick]`, `anchors?` `[along, up]`, `d?`, `length?`, `end?` (`auto`, `plain`, `plate`), `bolt?` (`bent`, `plate`), `count?`, `spacing?`, `out?`, `turn?` (degrees on the face), `exact?`, `name?`, `steel?`, `plate_steel?` | `target` is a slab, a footing, a column, a beam, a wall, a pile or a stair that is cast on the site. A steel plate with anchors, flush with the face nearest to `at`, or with `bolt` a group of anchor bolts of ГОСТ 24379.1-2012 that stand out by `out`. Without numbers a plate of 150 × 150 × 8 with four anchors of 10 mm. The length is the one in which the ribs hold the whole strength of the anchor in this concrete (SP 63.13330.2018, 10.3.24), and where there is no room for it a shorter one with plates at the ends; a bolt goes 25 diameters deep, with a plate 15. The place is the nearest one, to a centimetre from the edge of the face, where the plate and the least distances from the anchors to the edge have room and no bar is in the way (1 m at most); `exact`: there or not at all. In an element that `lay_rebar` laid the stirrups and the bars of the nets step aside for the anchors by 60 mm at most and none is cut (`bars_aside: {moved, stuck}`); when the part goes they come back. Later the part goes where its concrete goes, stays flush when that gets thicker, is copied and deleted with it. Written as `IfcDiscreteAccessory` (`ANCHORPLATE`) or `IfcMechanicalFastener` (`ANCHORBOLT`) with a type and the set `SKT_Embed`, tied by `IfcRelConnectsElements`; IFC2X3 too. Reply: `embed: {guids, name, at, looks, left, right, down, up, length, end, deep, concrete, mass, clear, bars_go_round, moved?}`, metres and kilograms; `left` ... `up`: from its middle to the edges of the face; `concrete`: how much there is behind the face; `clear: false`: it runs into bars that cannot step aside. How much a part carries is not reckoned. Refused: `embed_not_here`, `embed_no_face`, `embed_no_room` (with `exact` the nearest place in `fix`), `concrete_thin` (the thickest anchors that go in `fix`), `anchor_short`, `anchors_close`, `plate_thin` |
| `take_over_walls` | `targets?` (GlobalIds of walls; all the walls of other programs when left out) | C27, no `target`: walls of other programs become walls of SikkatuCAD in place (see *Walls of other programs* below); `taken: [{guid, name, thickness, height, height_end?, justify, layers}]`, `left: [{guid, name, why}]`, `ends_met`, `joins`. Also an operation: `{"op":"take_over_walls","targets":[...]}` is this edit |
| `split_wall` | `at` (metres along the wall from its start, or a point `[x, y]`) | `target` is a wall made by SikkatuCAD (a wall with a sloping top is refused for now): cut in two; the new half (its GlobalId is `guid`) keeps the height, thickness, line, layers and name, the doors and windows past the cut go with it (`openings_moved`), `lengths`. A cut through an opening is refused (`opening_at_split`) |
| `add_boundary` | `start:[x,y]`, `end:[x,y]`, `storey`? | a line between rooms where there is no wall (an open kitchen): an `IfcVirtualElement` with an axis; rooms treat it as a wall of no thickness and `space_unreachable` as open |
| `add_spaces` | `storey` (GlobalId or name), `adopt`?, `lang`? (`en`, `ru`, `zh`, `es`, `th`) | the rooms of `spaces_detect` as `IfcSpace` (parts of the storey), their bodies the outlines extruded to the height; derived (`SKT_Auto.Source = spaces`, `From` = the walls round them). `Name` is a number, `LongName` "Room N" ("Помещение N", "房间 N", "Espacio N"). After an edit of the walls of the storey they are made again in the same step (`spaces_updated`): a room keeps its GlobalId and names when its outline matches the old one by 90 % (intersection over union) or when most of each lies in the other; rooms that became one take the GlobalId of the larger and are named in `merged:[{into, names}]`. Spaces of another program are left alone (`spaces_exist`); `adopt: true` takes over those whose outline matches a found room by 90 %, keeping their GlobalIds and names |
| `add_covering` | `space`, `kind` (`FLOORING`, `CEILING`), `thickness?` | C14, no `target`: an `IfcCovering` by the room, tied with `IfcRelCoversSpaces`; derived, it follows the room (see *Rooms*) |
| `add_penetrations` | `clearance?`, `system?`, `storey?`, `shape?`, `merge?`, `merge_gap?` | C16, no `target`: openings (and sleeves) where the runs cross walls and slabs without one (see *Openings for the networks*) |
| `duplicate_storey` | `above?`, `systems?` (`same`, `new`), `shift_above?`, `height?`, `name?` | C15, `target` is a storey: the storey once more with all it contains (see *Storeys*) |
| `stair_fit` | the parameters of the `stair` preset | C15.3, `target` is a stair: a new layout that meets the norms, or `stair_does_not_fit` with alternatives |
| `build` | `payload` or `payload_file` (a JSON file of the API directory), `replace?` | C18, no `target`: the whole model in one request (storeys, walls, openings, rooms, slabs, stairs, elements, runs), built by the ordinary actions in one step |
| `add_slab` | `points:[[x,y],...]`, `thickness`, `z`?, `name`?, `storey`? | a slab over the outline (no `target`) |
| `add_column` | `at:[x,y]`, `width`, `depth`, `height`, `z`?, `round`?, `name`?, `storey`? | a column; `round: true` makes a circle of diameter `width` (no `target`) |
| `add_beam` | `start:[x,y,z]`, `end:[x,y,z]`, `width`, `depth`, `name`?, `storey`? | a beam between two points (no `target`) |
| `add_opening`, `add_door`, `add_window` | `at`, `width`, `height`, `sill`? | `target` is a wall: a void in it (and the door or window that fills it); `at` is the distance along the wall from its start to the centre; the default `sill` is 0 (a window: 0.9). The opening must stay inside the wall, under its top over its whole width and clear of the other openings of the wall (`opening_out_of_wall`, `wall_too_low`, `opening_overlap`, with the nearest place that works) |
| `add_opening` of what lies | `center: [x, y]`, `width`, `length`, `angle`? or `diameter`; `recess`? | `target` is a slab, a roof, a raft or a footing: a rectangle (`width` along X, `length` along Y, turned by `angle` degrees) or a circle straight down through it, `recess` metres deep from its level top. Nothing else is cut: `bars_through: {count, guids}`, `supports: [{guid, name, kind, where}]` (`above`, `below`, `through`), `over_openings`, `inside` (the share of the opening that is over the element), `concrete_m3`. `resize_opening` takes `width`, `length` or `diameter` of such an opening, `move` moves it |
| `slide` | `along` | `target` is a door, a window or an opening: shifts it along the axis of its wall (metres, positive towards the end of the axis) with what fills it. Refused when the result would leave the wall or overlap another opening of the wall. The reply carries `host`, `opening`, `fillers`, `along_m`, `axis`, `axis_from` (`Axis` or `local X`), `span_along_before_m`, `span_along_after_m`, `warnings` |
| `resize_opening` | `width`?, `height`?, `sill`? | `target` is a door, a window or an opening: the extruded rectangles of the opening get the new size, the centre along the wall stays; `sill` is the height of the bottom above the origin of the wall (without it the bottom stays). The filling gets the new `OverallWidth` and `OverallHeight`; **the body of the filling is not rebuilt** (a `warnings` entry says so). An opening whose profile is not a rectangle (for example `IFCARBITRARYCLOSEDPROFILEDEF`) is `not_supported_for_format`. The reply carries `width_m_before/after`, `height_m_before/after`, `sill_m_before/after`, `host`, `opening`, `fillers`, `axis_from`, `warnings` |
| `move_normal` | `by` | `target` is a wall: shifts it across its axis (metres, positive to the left of the axis direction seen from above) with its openings and what fills them. Walls joined to it (`IfcRelConnectsPathElements`) are **not** moved: a `warnings` entry names them. The reply carries `by_m`, `axis`, `normal`, `axis_from`, `followed`, `warnings` |
| `clone` | `dx`, `dy`, `dz`?, `count`? | copies of an element (up to 500) with its openings, what fills them and its parts (the bars and cages in its concrete, `parts` in the reply says how many); the copies get new GlobalIds and never carry the property set `SKT_Element` of the original (their other property sets are copied) |

A new element is a plain extruded solid, which every IFC viewer shows. Every record is checked against the release the
file declares (IFC2X3, IFC4, IFC4X3): a batch is all or nothing, so the model stays valid. `undo` takes a new element back
and the saved file is the same as before it.

**Drawing actions** (`target` = handle). `move`, `rotate`, `scale`, `mirror`, `clone`, `delete`, `explode`, `set_layer`,
`set_color`, `set_linetype` and `set_lineweight` take `targets: [...]` instead, up to 200 000 handles: one step of the
history, `rotate` and `scale` about the middle of them all unless `about` says another point, and the reply has `count`.
One handle that is not there refuses them all; what cannot be exploded stays and is counted in `left`.

| `action` | `params` | What it does |
|---|---|---|
| `set_layer` | `layer` | moves the entity to the layer (made if missing) |
| `set_color` | `aci` (0..256; 0 by block, 256 by layer) or `rgb` `[r,g,b]` | sets the colour |
| `move` | `dx`, `dy`, `dz` | translates the entity |
| `rotate` | `deg`, `about`? `[x,y]` | turns it about a point in the XY plane (default: the centre of its box) |
| `scale` | `factor` or `sx`, `sy`, `sz`; `about`? | scales it (default: about the centre of its box) |
| `set_text` | `text` | text of a TEXT, MTEXT, attribute or attribute definition |
| `delete` | | removes the entity |
| `set_xdata_guid` | `guid` | writes an identity for other programs: extended data of the application `SKT` |
| `set_geom` | the keys of `geom` that change (`get` shows them): `start`, `end` (LINE); `center`, `radius` (CIRCLE); `center`, `radius`, `a0`, `a1` (ARC, degrees); `pts` `[[x,y,bulge?],...]`, `closed`, `elevation` (LWPOLYLINE); `at`, `height`, `rot` (TEXT; MTEXT also `width`); `at` (POINT); `center`, `major`, `ratio`, `a0`, `a1` (ELLIPSE) | changes the geometry of one entity. Only entities in the XY plane (normal +Z); other types are `not_supported_for_format` |
| `clone` | `dx`, `dy`, `dz`?, `count`? (1..500) | `count` copies, each one offset further; `created` lists the new handles. A copy never carries the `SKT` identity of the original |
| `mirror` | `p1:[x,y]`, `p2:[x,y]`, `keep`? (default `false`) | mirrors about the line through `p1` and `p2`; with `keep` the original stays and the mirror image is a new entity |
| `explode` | | replaces the entity by the simpler parts the library splits it into (a polyline into lines and arcs); `created` lists them. An entity that cannot be split is `not_supported_for_format` |
| `set_linetype` | `name` (`ByLayer` for the layer's own) | sets the linetype. A name of the standard set (see `linetypes`) that the drawing does not have yet is added to it first, with the lengths converted to the units of the drawing; a name that is neither in the drawing nor standard is `bad_args` |
| `set_lineweight` | `value` in 1/100 mm (`-1` by layer) | sets the lineweight |
| `add_layer` | `name`, `aci` or `rgb`?, `linetype`?, `lineweight`? | makes a layer (no `target`); `linetype` follows the rule of `set_linetype` |
| `set_layer_props` | `name`, `visible`?, `frozen`?, `locked`?, `aci`/`rgb`?, `linetype`?, `lineweight`? | changes a layer (no `target`); `linetype` follows the rule of `set_linetype` |
| `delete_layer` | `name` | removes an **empty** layer (no `target`); layer `0` and a layer that still holds entities are refused |
| `sketch_add` | `item` (`plot`, `room`, `door`, `window`, `stair`, `entry`, `north`) and its parameters | C25, no `target`: one part of the house sketch for Sikkatu in one step of the history (see *House sketch for Sikkatu*) |
| `sketch_name` | `name`, `kind`? | C25, `target` is an outline of `SKT_ROOM`: the name of the room and what it is, whether it had a name or not (see *House sketch for Sikkatu*) |
| `sketch_copy_storey` | `from`, `to`, `openings?`, `replace?` | C25, no `target`: the rooms of a storey of the house sketch once more on another one (see *House sketch for Sikkatu*) |
| `set_units` | `insunits` (the `$INSUNITS` code, 0..24: 4 mm, 5 cm, 6 m, 1 inch, 2 foot, 0 unitless ...) | no `target`: the units of the drawing in one step of the history; the numbers of the entities stay, what they mean changes. `info` has `old` and `new`. The units it already has are `bad_args`. A house sketch takes `data.suggest_insunits` of `sketch-units-suspect` here |
| `make_block` | `name`, `handles:[...]`, `base`? `[x,y]`, `insert`? (default `true`) | turns entities into the block `name` (no `target`): they leave the drawing, `base` (default the lower left corner of their box) becomes the origin of the block, and one `INSERT` stands where they were (`insert: false` only defines the block). `created` lists the `INSERT`, `deleted` the entities. An existing name is `already_exists`; a name with `*` first or with one of `<>/\":;?*|=` and the comma is `bad_args` |
| `make_circles` | `handles:[...]` (one piece of each curve is enough), `block: NAME` (those of this block and of the blocks in it) or `all: true` | circles and arcs made of straight pieces (see `line_circles`) become `CIRCLE`s and `ARC`s in one step (no `target`): the pieces go, the new object has the layer, colour, linetype and lineweight of the first of them and stands in the same block. Reply: `created`, `deleted`, `circles`, `arcs`, `pieces` |
| `trim` | `path:[[x,y],...]`, `tol` | cuts a line away between the two places where others cross it (no `target`). One point is a tap: the nearest line within `tol`. More points are the way of a finger: everything that it crosses is cut. What stops the cut is all that is seen, the content of blocks too, but no text, dimension, leader or hatch. A line that nothing crosses goes as a whole. LINE, ARC, CIRCLE (it becomes an ARC), ELLIPSE, SPLINE and polylines keep their type, layer and look; when two parts are left the first keeps the handle. Reply: `changed`, `created`, `deleted`, `trimmed`, `whole` |
| `extend` | `path`, `tol` as above | draws the end that is nearer to the point on to the next object ahead: a line straight, an arc round, a polyline with its last piece. Reply: `extended` |
| `fillet` | `radius` (0 for a sharp corner) and `at:[x,y]` with `tol`, or `first` and `second` (a point on each line) with `tol`, or `target` (all corners of a polyline) | brings two lines to a corner. `at` takes the nearest corner: one of a polyline, or of two objects that meet there or would. Lines and arcs in any pair. What is too short for the radius is `too_big`; with `target` such corners stay and are counted in `left`. Reply: `corners` |
| `chamfer` | `distance`, `distance2`? and the same as `fillet` | the same with a straight cut; straight lines only |
| `offset` | `distance` with `side:[x,y]` (a point on that side), or `through:[x,y]`; `count`? (1..500), `erase`? | a parallel line of `target` (or `targets`): of a LINE, an ARC, a CIRCLE or a polyline. Sharp corners stay sharp, arcs keep their middle, a neck that is too narrow closes, so one outline may give two. Reply: `created`, `distance`, `lines` |
| `join` | `gap`? | the lines, arcs and open polylines of `targets` whose ends meet become one polyline, each chain of them one, closed when it comes back to its start. `gap` is how far two ends may be apart. Reply: `created`, `deleted`, `left` |
| `stretch` | `box:[x0,y0,x1,y1]`, `dx`, `dy` | what lies in the frame is moved, and lines that leave it follow with the end that lies in it; arcs keep their height, hatches go with their outline and dimensions show the new numbers. With `targets` only these. Reply: `stretched`, `left` (what lies across the frame and cannot be stretched) |
| `replace_text` | `text`, `with`, `case`?, `whole_word`?, `only`? (the `part`s of hits of `find_text`) | other words in the place of these in the whole drawing, blocks, layouts and hidden layers too, in one step (no `target`). The font and the colour of the letters stay. Texts on locked layers stay. Reply: `replaced`, `locked` |

**`add`** makes a new entity, in drawing units, in the XY plane. `type` and what `params` takes:

| `type` | `params` |
|---|---|
| `LINE` | `start:[x,y]`, `end:[x,y]` |
| `CIRCLE` | `center:[x,y]`, `radius` |
| `ARC` | `center:[x,y]`, `radius`, `a0`, `a1` (degrees, counter-clockwise from `a0` to `a1`) |
| `LWPOLYLINE` | `pts:[[x,y,bulge?],...]` (2 to 10000 points), `closed`? |
| `RECT` | `p1:[x,y]`, `p2:[x,y]` (opposite corners; a closed polyline) |
| `POLYGON` | `center:[x,y]`, `radius`, `sides` (3..360), `rot`? |
| `ELLIPSE` | `center`, `major:[x,y]` (vector of the major semi-axis), `ratio` (minor / major, greater than 0 and at most 1) |
| `TEXT`, `MTEXT` | `at:[x,y]`, `height`, `text`, `rot`?; MTEXT also `width`? (the width to wrap at; without it the note does not wrap) |
| `POINT` | `at:[x,y]` |
| `DIMENSION` | of what was touched: `of:[{h, at:[x,y]}]` (one or two objects; `at` says which piece of a polyline), `at:[x,y]` (where it stands), `kind`?, `text`?. A line gives its length (`kind` `horizontal` and `vertical` its size across and up), a circle its diameter, an arc its radius (`arc`: the length of its bend), two lines the angle that `at` lies in or, when they are parallel, their distance, two circles the distance of their centres, a line and a circle that of the centre from the line |
| `DIMENSION` | by points: `p1`, `p2`, `offset`, `kind`? (`aligned` by default, `horizontal`, `vertical`); `radius` or `diameter`: `center`, `radius`, `at`; `angle`: `vertex`, `p1`, `p2`, `at`; `arc`: `center`, `radius`, `a0`, `a1`, `at`; `text`? |
| `LEADER` | `pts:[[x,y],...]` (2 or more points, the arrow point first), `height`? (text height, default 2.5), `text`? (a note) |
| `INSERT` | `block` (the name of a block the drawing has, see `blocks`), `at:[x,y]`, `scale`? (default 1), `rot`? |

A `LEADER` with a `text` gets the note as an `MTEXT` next to its far end, its middle at the height of the end, on the
side the leader comes from; the file format does not tie the two
together, so moving the leader later does not move the note. Angles of the API are degrees (the library keeps radians). A bad number, a missing parameter or a layer name with
`/` is `bad_args` and nothing changes.

A `DIMENSION` made by this API or the app takes the dimension style that most dimensions of the drawing have, when its
letters fit the new one (between a five hundredth and a third of its size), so that a row of dimensions looks alike.
Otherwise it gets a style named `SKT_` and the text height (for example `SKT_2_5e0`), whose text height and arrow size are
about a thirtieth of the length being measured. A dimension that names a style the drawing has keeps it. The scene of a
dimension without a block of its own is drawn from `dim_build`: linear, aligned, radius, diameter, angle and arc length,
with their arrows and the number as the style writes it (`dimdec`, `dimzin`, `dimadec`, `dimazin`; the text of the
dimension overrides it); an ordinate dimension keeps the drawing of the library. A saved file gets a block for each of
these, so that a program which draws a dimension only from its block shows it. A dimension that came with a block takes it
along when it is moved, turned or copied, and is drawn anew when it is scaled, mirrored or stretched.

The target of `edit` must be an element the `scene` or `find` shows; another handle is `not_found`.

### Paper sheets (stage C30)

`layouts` names the paper layouts of a drawing; `{"op":"scene","layout":"A3"}` gives one as AutoCAD draws it: the
entities of the sheet (frame, title block, notes) and, through each viewport, the model at the scale of the viewport
(`paper = centre + R(twist) · (model − target − view centre) / scale`), cut at the rectangle of the viewport, without
the layers frozen in it. Lines, polylines, arcs and hatches are cut at the frame (an arc that the frame cuts comes as
a polyline); a text or a point is shown when its anchor is inside. The viewport of the whole sheet (id 1) and
viewports that are off draw nothing; the frame of a viewport is a closed polyline of type `VIEWPORT` on its layer.
Widths and dashes are scaled with the viewport, so they look on paper as in the model at that scale. The primitives
keep the handles of the model, so a pick on the sheet names the entity in the model; `paper_handles` lists the
entities of the sheet itself. A sheet is only looked at: edits go to the model. Not yet: viewports clipped by a
polygon (their rectangle is used; in a PDF they are cut at it), `view` and `view_set` of a sheet.

### On paper

`save_as_pdf` writes the drawing as a PDF, `plot` with the same parameters only says what would be on which page.

| Parameter | |
|---|---|
| `scale` | `50` is 1:50. Without it the first scale of a ruler at which all of it is on the page; with `fit: true` it fills the page, whatever the scale |
| `paper` | `A4` (the default), `A3` ... `A0`, `A5`, `Letter`, `Legal`, `Tabloid`, `ANSI C` ... `ANSI E`, `ARCH A` ... `ARCH E`, or `[width, height]` in millimetres; `landscape` `true` or `false`, otherwise whichever is better; `margin` in millimetres (7) |
| `area` | `[x0, y0, x1, y1]`, the part of the model that is wanted; otherwise all of it (without what lies far away from the rest). `center` `[x, y]`: what is in the middle of the paper |
| `tiles` | `true`: what does not fit goes over several pages, named `A1`, `A2` ... `B1`. Neighbours show 10 mm of the same, a dashed line marks where to cut, a small plan shows where the page belongs. Pages with nothing on them are left out |
| `sheets` | `"all"`, or names of layouts: the paper sheets of the drawing, one page each at their own size, as their plot settings say (paper, turn, window or extents, offset, scale, `monochrome.ctb` and `grayscale.ctb`). With `paper` they are printed smaller to fit it, or with `tiles` in parts at their own size. `[]`: no drawing, only the pages of the notes |
| `colors` | `own` (the default: as in the drawing, or as the plot style of the sheet says), `color`, `black`, `grey`. White lines are black on paper, and lines too light to be seen on it are darker |
| `hidden_layers` | names. Layers that are off, frozen or not for plotting, and `Defpoints`, are never printed |
| `unit` | millimetres to a unit, for a drawing that does not say its unit |
| `strip` | `false`: without the foot of a page of the model (the title, the scale, the date, a ruler of 100 mm that shows whether the printer kept the size) |
| `notes` | `true` or `"open"`, `"all"`, or a list of guids: numbered pins on the drawing, and pages behind it with the text, a piece of the drawing around the place, the photographs, and the recordings as attachments |
| `title`, `author`, `date`, `words` | texts for the pages; `words` in the language of the reader: `m`, `mm`, `ft`, `in`, `notes`, `open`, `closed`, `assigned`, `due`, and `.` for the point of a fraction |

The reply: `{pages: [{paper, window, shows, k, sheet?, own?, scales?, tile?}], scale, tiles: [columns, rows], unit,
unit_unknown, imperial}` and from `save_as_pdf` also `pages_total`, `notes`, `notes_pages`, `path`, `bytes`, and `pictures_left_out` when
pictures of the drawing were not found or do not read (their frames are printed). `window` is
where the drawing is seen on the page (millimetres from the lower left corner), `shows` the part of the drawing there, `k`
millimetres of paper to a unit, `scales` those of the viewports of a sheet. `plot` with `about: true` lists what can be
chosen: `{papers, scales, sheets: [{name, paper, viewports}], imperial, unit_unknown}`.

In the file lines are lines, arcs are curves and texts are texts, in every script, that can be searched for and copied; the
layers of the drawing can be switched on and off; the scale of the page and of every viewport is written in it for programs
that measure in PDF files; a printer is asked not to fit it to its paper. It meets PDF/A-2b, with recordings inside PDF/A-3b.
A viewport is cut at its edge, also at one that is a polygon or a circle, and its dashes follow `$PSLTSCALE`. The drawing and
what is unsaved in it stay as they are.

A sheet with a frame of a known paper (one of `sheet_set`, or of SIKKATU) is a page of its own: `save_as_pdf` prints it on that
paper at its scale, whatever `paper` and `scale` say, and without the foot of the page. `plot {about: true}` says so:
`framed: {paper, scale}`.

### Sheets of a set

`sheet_set` on a model makes drawings, one for each sheet: DXF AC1027, the building at 1:1 in millimetres, the frame and the
title block (form 3 of ГОСТ Р 21.101-2026) at the scale of the sheet, no paper layouts. The first sheet is the general data:
the list of the sheets, the documents referred to and attached, the general notes. Nothing is made up: what neither the model
nor the request says is empty and is a finding.

| Parameter | |
|---|---|
| `what` | any of `general`, `plans`, `schemes` (where the elements of concrete stand, with their marks), `formwork` (plans and sections of the concrete itself with its sizes, openings and heights, and the area of the boards), `steel` (each of them with its bars), `nodes` (details: walls and columns on their foundation and at the floors, walls where they meet), `embeds` (the list of the embedded parts with their places, and a drawing for each kind), `bars` (the schedules); without it all that the model has. Asked for by name, `schemes` and `formwork` are made of a model without bars as well |
| `storeys` | GlobalIds or names, otherwise each storey with walls |
| `lang` | `ru` (the default), `en`, `zh`, `es`, `th` |
| `paper`, `scale` | `A3` ... `A0`; `50` is 1:50, for the plans, the schemes and the formwork. Without them the first of these on which the plan, its dimensions and its tables have room: A3 at 1:50, 1:75, 1:100, A2 at 1:75, 1:100, A3 at 1:200, A1 at 1:100, A2 and A1 at 1:200, then A0 |
| `steel_scale` | the scale of the elements with their bars, otherwise the program chooses it by their kind: the first paper and scale of its list at which few lines go through what is written |
| `node_scale` | the scale of the details, otherwise the largest of 1:15, 1:20, 1:25, 1:40, 1:50 at which they need the fewest sheets |
| `ready` | drawings that another program has made ready, `[{"path": ...}]` or names: each has a frame of a known paper. They get the numbers of the set, and what form 3 in their corner leaves empty is filled in; where nothing stands in the corner the form is drawn, and a title block of another form is left as it is (`other_block`). Of two files of one name the later one stays. `"beside"`, alone or in the list, are all that lie with the model: `A-01_plan.dxf` and its like in the folder `drawings` beside it or, when there is none, right beside it. Without `ready` those that are among the `old` ones stay, `[]` takes them out. See *Sections* below |
| `own_plans` | `true`: the plans of the storeys are drawn although ready ones are there |
| `height`, `zero` | the cut over the floor (1.2 m); the height of level 0.000 over the sea in metres, otherwise that of the model |
| `notes`, `references`, `attached` | general notes of one's own; documents, each `{designation, name, note}` |
| `documents` | `true`: each sheet is a document of its own, `CODE.1`, `CODE.2` ... |
| `stamp` | `{designation}` or `{code, mark?, marks?: {A, S, R}}`, `object`, `building`, `stage`, `organisation`, `customer`, `people: [{role, name, date}]` (six rows), `changes: [{no, parts, sheet, document, date}]`, `agreed: [{role, name, date}]`, `inventory: {no, replaces}`, `fields` (attributes of a title block of one's own by their tags). An empty text for `object`, `building` or `stage` keeps the words of the model away |
| `stamp_file` | a DXF or DWG that is a title block with attributes, in millimetres at 1:1; `false`: the form of the standard again. Without it `old` sheets keep what they have |
| `old` | the sheets of the time before, `[{"path": ...}]` or names of the API directory: what was asked for then is asked for again, unless the request says something else |
| `dry` | `true`: only what would come, no texts of drawings |
| `about` | `true`: only the names for the title block, those of the model or of the sheets that lie with it: `{object, building, stage?, organisation?, bars, embeds, sikkatu, zero, beside: [{file, sha}]}`; `beside` are those sheets, `sha` the SHA-256 of each file |

The reply: `{format: "dxf", total, problems, bars?, gone?, sets?, ready_plans?, outdated?, other_house?, sheets: [{no, set?, kind, name, file, paper, scale, storey?, from?, sha?,
other_words?, outdated?, other_house?, text, problems, old?, state?, differs?, words_before?, words_now?, by_hand?}]}`. `kind` is `general`, `plan`, `ready`, `scheme`, `formwork`, `steel`,
`nodes`, `embeds`, `product` (the drawing of an embedded part, A4, a document of its own `CODE.И-МН1`, not counted among the sheets),
`spec` (a specification that had no room beside its element) or `bars`. `bars: {total, drawn, missing}` counts the bars of the model on the
finished drawings; `missing` are GlobalIds of those that belong to no element of concrete. `text` is the drawing, `file` a name for it. With `old`: `state` is
`same`, `changed` or `new`, `words_before` and `words_now` what is written otherwise (twenty at most), `gone` are the sheets that
the model has nothing for any more, and `by_hand` is what a person has done to the sheet: `{added, changed, deleted, dropped,
doubtful: [{text, at}]}`. What was added stays, what was moved or deleted stays so as long as the model has the thing;
`doubtful` are words that a person has changed where the model has changed too, `dropped` lines and dimensions of that kind.

*Sections.* The letter and the number that the file of a ready sheet begins with (`A-01…`, `S-01…`, `R-04_rafters.dxf`) name its section, and each section
is a set of its own: a mark, the general data with the list of its sheets, numbers from 1 in the order of the files. The plans of the program go
with `A` (mark `АР`), all that it draws of the concrete with `S` (`КЖ`); `R` is the roof, `КМ` when the rafters of the model are of steel and `КД`
otherwise; another letter is its own mark. `stamp.marks` gives others. `sets` of the reply is `[{letter, mark, designation}]` in the order of the
sheets, `set` of a sheet its mark when there are several. In a set of ready sheets alone, one of them whose name begins with *General data* (in
any of the languages) is its general data; beside sheets drawn here it is one sheet more. The first general data list the sets, the lists of sheets name the file (`R-04`) beside
the sheet, and a text with `sheet:R-04` in its XDATA `SKT` gets the number that this sheet has now (from another set `КД-2`). A sentence that names a sheet (*on sheet R-04*) says the
number too; the words that it had at first stay in its record as `said:`, for the next numbers. Ready sheets without
such a letter are numbered through with all the others, as before; beside sheets that have one they go with `S`.

*Ready sheets against the model.* Lines and words that have `guid:<GlobalId>` in their XDATA `SKT` tell what a sheet shows. A sheet of the
section `A` (or without a letter) with four fifths of the walls, the windows and doors and the rooms of a storey is its plan: the program draws none of its own,
and `ready_plans` is `[{storey, name, from}]`. `outdated` of a sheet is `[{guid, how, name}]`: `moved` (a wall, a column or a window that the plan
has more than 30 mm elsewhere or of another size; the other sheets that show it say so too), `gone` (not in the model any more) or `new` (not on
the plan of its storey). A sheet more than half of whose elements the model does not have is of another house: `other_house: true`. At the top both count the
sheets. `sha` is the SHA-256 of the file that the sheet was taken from: the one that lies there now has another when it is newer. What all title
blocks of the ready sheets say alike of the object, the building, the stage and the organisation is written on the sheets drawn here as well, unless the
request says something else; never who has signed.

*Links of the sheets.* Words with `sheet:R-04` or `no:7` in their XDATA `SKT`, and *sheet 7* in words, lead to that sheet: the numbers and the names in the list of the
sheets, the number of the sheet at the mark of a cut and at the ring of a detail. `sheets_pdf` writes them as links of the PDF; `sheet_links` tells them,
and `sheet_at` which element stands at a place.

The drawings of the bars. Elements that are alike to 5 mm, with the same bars in the same places, are one mark; beams in one line are one
beam, slabs poured side by side one slab. A mark is the `Tag` of the element when that is letters and a number, otherwise letters by ГОСТ
23009-2016 with `м` for what is cast on the site, `Св` for a pile that is driven (in other languages `C1`, `B2`), and a number in the order of the drawings. Bars at one
step are one line with the step, the number and how far the row goes; where a bar has stepped aside the least and the largest step are
written (`190…210`). A line of a bar has in its XDATA `SKT` a `bar:<GlobalId>` for every bar that it stands for, in equal elements too.
A column that goes up through several floors is on the formwork sheet of each of them with the part that is cast there.
Construction joints are on the formwork sheet with their distances, the numbers of the pours on both sides and a table of the pours, and on the
drawings of the bars that are lapped at them.
A detail shows the concrete and the bars as they lie in the model; places that look alike are one detail with their number, and the layout
schemes send to it. Embedded parts are on the formwork sheets with their marks (`МН1`, bolts `АБ1`; in other languages `EP1`, `AB1`), on the
sheets of the elements they are in, in the specifications and in the table of the steel.
A house that SIKKATU has designed is refused with `sikkatu_draws_itself` unless `ready` sheets come with it. Of a `ready` sheet `from` is the
file it was, `other_words` the graphs that have other words than the request.

A sheet remembers what it was made from in an XRECORD `SIKKATU_SHEET` of its root dictionary (DXF and DWG). An element whose
size, opening or concrete was changed after the calculation, or that has a bar less or elsewhere, puts a warning over the title block of each sheet that shows it.
An edit of that kind writes the mark into the element, the property `Checked` = no in the set `SKT_Strength`, so it goes with
the saved file, and `quick_report` has `strength: "not_checked"`. The program never writes yes. Whoever has checked the element does:
`set_prop {pset: "SKT_Strength", name: "Checked", value: true}`; the next edit takes it back. `compare` does not count the mark as a change.

`problems` of a sheet and of `sheet_check`: `word_on_word`, `word_outside`, `empty_view`, `room_no_name`, `room_no_area`,
`opening_no_mark`, `opening_no_size`, `no_such_sheet` (a text sends the reader to a sheet that is not there), `empty_graph`,
`graph_too_long`, `no_title_block`, `other_block` (a title block that is not form 3: the number is not in it), `no_frame`.

Saving a sheet of SIKKATU answers `sikkatu_sheet: true`: its next release draws the sheet anew, the change stays in this file.

### Notes on a drawing

A note of a drawing has a place: `at` `[x, y]` in units of the drawing, on the model or, with `sheet`, on a paper layout
(in its units). `shapes` are drawn there: `[{"kind": "cloud", "points": [[x, y], ...]}]`, where `kind` is `line`, `arrow`
(its head is at the last point), `box` or `cloud` (around two corners, or along a closed line of the hand). `handles` are the
entities that it is about. `photos` are names of JPEG or PNG files, `voice` a recording (`m4a`, `mp3`, `ogg`, `wav`, `3gp`,
`seconds` its length): files of the API directory (upload them first), in the app and `cadtool` also absolute paths. They are
copied into the notes. `text` may be left out when a photograph or a recording says it. `due` is a day (`2026-12-30`).

`notes` lists them with their numbers: `{n, guid, title, text, author, date, status, at, sheet, lines, handles, assigned?,
due?, priority?, modified?, modified_by?, comments?: [{author, date, text}], photos?: [{file, bytes}], voice?: [{file, said,
bytes}]}`; `lines` are the shapes as straight pieces `[x0, y0, x1, y1]`. The number of a note is its place in the list, the
same on the screen and in the PDF. `notes` with the `stamp` of an earlier reply answers `{same: true}` while nobody has
changed the file.

They are kept in `NAME.bcf` beside the drawing (`plan.edited.dxf` has the notes of `plan.dxf`; a model of the same name has its
own in the same file and lists only those). For another program a note is a topic with an `OrthogonalCamera` that looks down on
the place in metres, the shapes as `Lines`, photographs as snapshots of further viewpoints and the recording as a document.

### Walls of other programs (stage C27)

`take_over_walls` makes a wall of another program (Sikkatu, ArchiCAD, Revit ...) a wall of SikkatuCAD in place, so
joins, `set_wall_layers`, `split_wall` and walls that follow a moved wall work on it. A wall is taken when:

* it has a straight `Axis` (an `IfcPolyline` on one line, or an `IfcTrimmedCurve` of an `IfcLine`);
* its body has one thickness along the wall (every face is one of two sides), a level bottom and a top that is one
  straight line: level, or sloping from one end to the other (under the slope of a roof);
* the sum of its layers (`IfcMaterialLayerSetUsage`) is the thickness of the body (5 mm).

It keeps its GlobalId, name, property sets (`SKT_Element` of Sikkatu among them), openings and what fills them; its
placement moves onto the start of its line (what is placed in the wall stays where it is in the world), its axis and
body are written as SikkatuCAD writes a wall, its layers go in the order of SikkatuCAD (from the right face to the
left) and `SKT_Wall` gets `Thickness`, `Height`, `Justify` (`axis`, `left`, `right`: from the body; a line elsewhere
becomes the middle line) and `Offset`. A sloping top is the level body clipped by the plane of the top
(`IfcBooleanClippingResult` with an `IfcHalfSpaceSolid`) and `HeightEnd` (the height at the end of the line). Ends
that stop on the face of a neighbour (a corner of faces, a tee) or at a column where walls meet (as Sikkatu stops
them) go onto the middle line of the neighbour, and the joins are made in the same step. Everything else is `left`
with `why` (a gable, a body that changes thickness, no axis ...).

### House sketch for Sikkatu (stage C25)

Sikkatu takes the plan a person drew (decision 23 of Sikkatu): closed outlines on agreed layers with a name inside
each room. `new_dxf {"template": "house_sketch"}` makes such a drawing, `edit` with the action `sketch_add` (no
`target`) adds one part of it in one step of the history, and `sketch` reads it back with the checks of Sikkatu's
`sketch.read`. Anything else of the API works on it as on any drawing (`undo`, `save_as_dxf`, `view`).

| layer | entities | meaning |
| --- | --- | --- |
| `SKT_PLOT` | one closed LWPOLYLINE | the plot |
| `SKT_ROOM` | closed LWPOLYLINEs | rooms, along the axes of their walls |
| `SKT_LABEL` | TEXT or MTEXT inside an outline | the name of a room; XDATA `SKT` `kind:<kind>` |
| `SKT_ENTRY` | POINT or short LINE | the entrance |
| `SKT_NORTH` | LINE | towards north (without it north is +Y) |
| `SKT_DOOR`, `SKT_WINDOW` | LINE along a side of a room | its middle is the place, its length the width |
| `SKT_STAIR` | closed LWPOLYLINE | a stair from this storey to the next |

A storey is a suffix: `SKT_ROOM-2` is the second storey, a layer without one the first. The plot, the entrance and
the north belong to the site and have no suffix. `kind` is one of the 15 of Sikkatu: `living`, `kitchen`, `dining`,
`bedroom`, `bathroom`, `toilet`, `hall`, `corridor`, `stair` (a room of a stair: Sikkatu takes its outline as the
stair), `office`, `storage`, `utility`, `terrace`, `carport`, `other`; a label without XDATA
gets its kind from its words (English, Russian, Chinese, Mexican Spanish: *Recámara*, *Medio baño*, *Cochera* ...).

`sketch_add` `params` (lengths in drawing units, the millimetres of the template):

| `item` | `params` | What it does |
|---|---|---|
| `plot` | `pts:[[x,y],...]` | the plot; a plot that was there is replaced (`deleted`) |
| `room` | `storey`? (1 by default), `pts`, `kind`, `name`? (the kind by default) | the outline and its name as an MTEXT in the middle of it (the point inside farthest from its sides), 250 mm high, with XDATA `kind:<kind>`; the reply has `label`, `kind`, `name`, `area_m2` |
| `door`, `window` | `storey`?, `at:[x,y]`, `width`, `reach`? (1000 mm) | a line along the side of a room of the storey nearest to `at`, `width` long, its middle at the foot of `at` (moved along the side so the whole opening is on it). No room: `not_found`; no side within `reach`: `not_found`; a side shorter than `width`: `bad_args` |
| `stair` | `storey`?, `pts` | a stair from this storey to the next |
| `entry` | `at` | the entrance (a POINT) |
| `north` | `from`, `to` | the direction to north; a north that was there is replaced |

A room of the sketch is several objects: its outline, its name, its doors and windows. These edits keep them together,
each in one step of the history:

* `move`, `rotate`, `mirror`, `clone`, `delete` with `target` the outline of a room and `"with_parts": true` in `params`
  take its parts along: the labels in it (of rooms that lie one over another, a label belongs to the one in whose middle
  it stands), the doors and windows on its sides (within 300 mm and along the side), the stair in it and, on the first
  storey, the entrance. A label goes where the room goes and is neither turned nor mirrored. `delete` leaves a door that
  is on the side of a neighbour too. `rotate` without `about` turns the room about the middle of its box. The reply has
  `parts`, the handles; without `with_parts` an edit is of the outline alone. Not a room: `bad_args`.
* `sketch_name {name, kind?}` with `target` an outline: the text of its label and `kind:<kind>` in the XDATA; a room
  without a label gets one. Without `kind` the words say it, `other` when they say none. `set_text` of a label brings its
  `kind` after its new words too (it kept the old one, and Sikkatu read an office as the living room it had been).
* `sketch_copy_storey {from, to, openings?: true, replace?: false}` (no `target`): the outlines, the labels and, unless
  `openings` is `false`, the doors and windows of the storey `from` on the storey `to`. Doors that lead out of the house
  stay behind (`doors_left` of the reply), and so do stairs: they go from one storey to the next. A storey that has rooms
  is `already_exists`; with `"replace": true` its rooms, labels, doors and windows go first (`deleted`). The reply counts
  `rooms`, `labels`, `doors`, `windows`.

`sketch` answers `{sketch, ok, issues:[{code, level, handles, storey?, data?}], plot: {h, pts, area_m2, built_m2,
built_share, at}, rooms:[{h, storey, area_m2, closed, label: {h, text, kind}, at, pts, parts}], storeys, openings, stairs,
entries, north}`. `parts` are the handles that `with_parts` takes along. `sketch` is `false` for a drawing that has none of the layers (then nothing else is judged); `ok`
is `true` when no issue is an `error`. The codes, thresholds and rules are those of Sikkatu's `sketch.read` after its
PR 3.13 (`data/sketch.json`, `opening_reach_mm` of `data/sketch_plan.json`); the sketches of Sikkatu
`tests/sketch/s01`–`s10`, `p01`–`p05` give the codes Sikkatu gives them (`tests/fixtures/sikkatu-*.dxf`).

How the sketch is read (PR 3.13 of Sikkatu):

* **Outline.** Repeated points go. A last point on the first one, or not farther than 50 mm from it (in millimetres by
  `$INSUNITS`), goes while more than three are left, and the outline is closed (gap 0): the click that closes it. A
  side with a `bulge` (to the next vertex; of a closed polyline also from the last to the first) is read along its arc,
  halved until the sagitta of a piece (`|b| × chord / 2`) is at most 20 mm, 16 halvings at most; the middle of an arc
  is the middle of its chord plus `(dy, −dx) × b / 2`, a half of it has the bulge `b / (1 + √(1 + b²))`.
* **Name.** A TEXT or an MTEXT decodes `\U+XXXX`, then loses its markup. Its first line is always the name; a later
  line that is a number (digits, a point or a comma) and one of the units `м²`, `м2`, `m²`, `m2`, `кв.м`, `кв.м.`,
  `квм`, `sq.m`, `sqm` (spaces aside, any case) is no part of it ("Спальня 1\P14,2 м²" is "Спальня 1"). No control
  characters, braces or angle brackets, single spaces, at most 60 characters.
* **Units.** In this order, the first that does not fit is the only finding: the objects of the known layers spread
  over more than 10 km (`data.extent_mm`); the long side of the plot is shorter than 3 m or longer than 2 km
  (`data.side_mm`); the median of the long sides of the rooms (the upper one of an even count) is shorter than 1 m or
  longer than 40 m (`data.room_side_mm`: a sketch without its plot drawn in metres in a drawing of millimetres).
  `data.suggest_insunits` is the first of 4 (mm), 6 (m), 5 (cm), 1 (inch), 2 (foot), other than the units of the
  drawing, in which the size fits; `data.insunits` those of the drawing. `edit` `set_units {insunits}` sets them in
  one step of the history (the app offers it as a button of the check).
* **Far from the origin.** When the objects of the known layers lie farther than 1 km from the origin of the drawing
  and spread over at most 10 km (UTM coordinates, metres from a far point), Sikkatu reads the sketch from the corner of
  the box of the plot (without a plot, of all the objects) floored to a whole metre: `data.origin_mm` `[x, y]`. The
  drawing keeps its coordinates, and so do the points of this answer.
* **Rooms named.** A finding about a room carries its caption, the first label of its storey inside it in the order of
  the file: `data.room` (`sketch-open-contour`, `sketch-self-intersect`, `sketch-room-outside-plot`,
  `sketch-label-many`; `data.room` and `data.other` of `sketch-room-overlap`); `sketch-label-missing` has
  `data.area_m2` of the room (to 0.1 m²).

| code | level | what |
| --- | --- | --- |
| `sketch-units-suspect` | error | the sizes do not fit the units of the drawing (the extent of the objects, the plot, the usual room: see above), with the units that would fit; nothing else is judged then |
| `sketch-origin-moved` | warning | the sketch lies farther than 1 km from the origin of the drawing: Sikkatu reads it from the corner of the plot (`data.origin_mm`); nothing needs fixing |
| `sketch-entity-unused` | warning | objects of layers whose names start with `SKT_` that the reading does not take: a type it does not read on that layer (a CIRCLE on `SKT_ROOM`, a LINE on `SKT_PLOT`, a TEXT on `SKT_ROOM`), a layer it does not know (`SKT_TREE`), a storey beyond 9. One finding for the sketch: `handles` all of them, `data.items` `[{h, layer, type}]` in the order of the file, `type` the DXF type |
| `sketch-open-contour` | error | an outline of a room is open by more than 50 mm (a smaller gap counts as closed, a last point that near the first goes) |
| `sketch-self-intersect` | error | an outline crosses itself |
| `sketch-room-outside-plot` | warning | a room has more than 0.01 m² outside the plot |
| `sketch-room-overlap` | warning | two rooms of one storey overlap by more than 5 % of the smaller |
| `sketch-label-unknown` | warning | a label without XDATA whose words say no kind (a label with `kind:other` is the person's own choice: no remark) |
| `sketch-label-missing` | warning | a room has no name inside |
| `sketch-label-many` | warning | a room has more than one name inside |
| `sketch-opening-off-wall` | warning | the middle of a door or window is more than 300 mm from every side of the rooms of its storey: Sikkatu does not put it (`sketch_add` puts it on the side exactly) |
| `sketch-stair-missing` | warning | a storey above the first has no stair coming to it: a `SKT_STAIR`, or a room of the kind `stair` on the storey below |
| `sketch-plot-missing` | warning | there is no plot |
| `sketch-plot-many` | warning | there is more than one plot |

### Openings for runs (stage C17), kinds of door (C15.2), a palette of one's own (C13.3)

* `add_penetrations` (no target) `{clearance?, system?, storey?, shape?, merge?, merge_gap?}`: an `IfcOpeningElement`
  (`OPENING`) through `IfcRelVoidsElement` in every wall and slab that a segment passes without one. Its size is the
  outer size of the segment plus twice `clearance` (metres; without it, the `penetration_clearance` of the segment's
  system in the palette; a segment of no system there and no `clearance`: `reason: clearance_not_set`), lengthened by
  the lean of a pipe that passes at an angle; round for a round segment passing straight, a rectangle otherwise and
  for all with `shape: "rect"`. With `merge: true` the openings of one host closer than `merge_gap` (metres, or
  `"2d"`: twice the larger of the two, the default) become one rectangle; the pipes of a refrigerant pair
  (`bundle` in the palette) always share one when closer than 2d. Besides `SKT_Auto` the opening carries
  `SKT_MepOpening`: `Kind` (as the table), `For` (the segments), `Sleeve` (by the palette), `Locked` (false). The
  palette reply has `systems` (per system type: bend and tee angles, joint deflection, clearances, sleeve, the kind of
  opening and the source of each number), `openings` (`edge_distance`, `spacing`), `materials` (`id`, `name` in `lang`,
  `category`: `structure`, `insulation`, `finish`, `membrane`, `air`; `ventilated`; `user`) and `wall_types` (`id`,
  `name`, `layers: [{material, name, thickness, ventilated}]`, `thickness`, `user`, `source`): starting points whose
  thicknesses are meant to be changed. Reply: `openings` (made), `penetrations`,
  `had_opening`, `skipped` (`passage_too_flat`: the axis is within 12° of the face). The opening is derived:
  `SKT_Auto.Source = penetration`, `From` = the GlobalIds of its segments (and `Clearance`, `Shape`, the size). When
  one of those segments changes, the opening is made again in the same step (`penetrations_remade` in the reply);
  when the segment is deleted, so is the opening.
* `add_door {..., kind?, kind_name?}`: how the door opens, written into `IfcDoor.OperationType`: `single_swing_left`,
  `single_swing_right`, `double_door_single_swing`, `double_swing_left`, `double_swing_right`, `sliding_to_left`,
  `sliding_to_right`, `double_door_sliding`, `folding_to_left`, `folding_to_right`, `double_door_folding`,
  `rollingup`, `revolving`, `userdefined` (with `kind_name`). The enum value itself is taken too. `get` of a door
  answers `door: {kind, operation, moves, side, leaves, kind_name?}`; `palette` lists the table as `door_kinds`. An
  IFC2X3 model keeps the operation in the door's style, which is not written: `reason: door_kind_ifc2x3`.
* `palette_add {file}` (no session): a palette file of one's own, in the format of `rust-bridge/assets/palette.json`,
  joins the built-in palette: its items go into the sections of the same `id` (new sections at the end), `palette`
  marks them `user: true` and `add_preset` takes their ids. Every item is held to the rules of the built-in ones
  (class, predefined type, system, ports, parts); a broken file is refused whole (`reason: palette_bad_file`,
  `details.problems`). A new file replaces the one added before. The app keeps it as `palette.user.json`. The file may
  also carry `materials` and `wall_types` of one's own (in the format of the built-in ones; a file with only these is
  taken): `palette` lists them with `user: true` and `add_wall {type}` takes their ids; the reply counts `wall_types`.

### Sleeves, sheets for the factory, standard sets (C13, C17.3)

* Sleeves. A segment of a system with `sleeve: true` in the palette (water, sewage, drainage, refrigerant) gets a
  sleeve from `add_penetrations`: the smallest pipe of the sleeve set (`sleeves` of the palette; built in: PVC-U by
  TIS 17, classes 5, 8.5 (default) and 13.5, and steel pipes by GOST 3262-75, `[outside diameter, wall]` in mm;
  `sleeves.default` of a palette of one's own chooses) whose inside is at least `gap_min`
  (5 mm) larger than what passes (a pipe at an angle: the width of its slant through the thickness; a refrigerant
  pair: the circle around both). The opening is the outside of the sleeve. The sleeve is an `IfcBuildingElementProxy`
  (`USERDEFINED`, `ObjectType` `SLEEVE`) in the opening (`IfcRelFillsElement`), contained in the host's storey, with a
  hollow circle extruded through the host (through a slab: `slab_above`, 30 mm, over the finished floor: over the screed and the covering that lie on the slab there, or
  over the slab itself), its material
  (`IfcRelAssociatesMaterial`, `PVC-U` or `Steel`) and `SKT_Sleeve` (`OuterDiameter`, `WallThickness`, `InnerDiameter`,
  `Length`, `Material`, `Set`); `SKT_Auto.Source = sleeve`, `From` = the opening. It is made again and goes with its
  opening; deleting the host deletes it; deleting the sleeve alone keeps the opening (`SKT_MepOpening.Sleeve` false).
  A pipe larger than every sleeve gets a plain opening with the gap, named in `sleeve_not_available`. The reply counts
  `sleeves`. `penetration_table` rows add `sleeve_od_mm`, `sleeve_wall_mm` (tenths), `sleeve_length_mm`,
  `sleeve_material`, `sleeve_material_name`, `sleeve_set`, `sleeve_set_name` (in `lang`), `sleeve_id`; the CSV appends
  the first four columns after `source`.
* `wall_elevations {walls?, storey?, all?, lang?}`: each wall seen from the right of its axis (the outside of an outer
  wall), in millimetres from the start of its axis and from the floor of its storey: `x0`, `x1`, `z0`, `z1`, `length`,
  `thickness`, `external`, `openings` (doors, windows and other openings: `kind`, `x0`..`z1`, the filling) and `runs`
  (the rows of `penetration_table`). Without `walls`, the walls that have an opening (`all: true`: every wall).
* `wall_sheets {walls?, storey?, all?, lang?, title?}`: the same as a DXF drawing in millimetres (`text`), one sheet
  per wall: the elevation, the openings of doors and windows crossed, the openings of runs (a sleeve: its outside and
  inside, a plain one crossed) with marks, chains of dimensions under the wall (centres of the openings for runs,
  edges of doors and windows, the length), from the floor to each centre and to sills and heads, the overall height,
  and the table of the marks on this wall (`Mark`, element, size, number, systems) with notes. A mark is one sleeve
  (outside, wall, length, material) or one size of opening, across the drawing (`S1`…, `O1`…; Russian `Г1`…, `О1`…; Spanish
  `C1`…, `V1`…); the reply lists them (`marks`: `mark`, `sleeve`, `element`, `size`, `count`). Words in `en`, `es`
  (Mexico: *Alzado del muro*, *Camisa*, *Vano*), `ru`, `th`, `zh`; text
  style TrueType Tahoma (Latin, Cyrillic, Greek, Thai); every dimension has its block (`*D…`). Nothing to draw:
  `reason: nothing_to_draw`.
* Standard property sets (C13). `standard_sets {guid}`: the sets of the IFC standard that apply to the element (by
  class and predefined type) with their properties (`kind`: single, enumerated (with `enums`), bounded, list, table,
  reference, complex; quantities: length, area, volume, count, weight, time). `set_prop {pset: "Pset_…" | "Qto_…",
  name, value}` writes by the definition: an enumerated value must be one of the list (`standard_value_unknown`), a
  property the set does not have, a set that does not apply or does not exist are refused
  (`standard_property_unknown`, `standard_set_not_applicable`, `standard_set_unknown`); a set shared with other
  elements is copied for this one (`unshared`); `null` removes the property, the last one removes the set
  (`set_removed`). Walls, slabs and rooms of SikkatuCAD carry their base quantities (`Qto_WallBaseQuantities`,
  `Qto_SlabBaseQuantities`, `Qto_SpaceBaseQuantities`), rewritten when they change; `Pset_WallCommon.IsExternal` follows
  the rooms; the size of a segment and its ports goes into their `Pset_…TypeCommon` / `Pset_DistributionPort…` too.

### Networks, mounting, walls and rooms, stairs, build, notes (C12, C14, C15, C16, C18.8, C19)

* `run_directions {from, dir?, first?, system?, ray: {origin, dir}, min_length?, prev?, px_per_degree?}` (no session):
  the candidates for the next piece of a run (straight on, each bend of the system left and right, up and down; from a
  port with `first`: the port's direction), each with the point of its line nearest to the touch ray and the angle it
  is seen at; `winner` (the smallest angle; `prev` stays when the new one is better by less than 4 px).
* `add_run`: every turn of the path is a bend of the system (`bend_angles`) within `max_joint_deflection` (at least
  0.5°), or a joint (a turn up to `max_joint_deflection`: no bend); any other is refused (`bend_angle_not_available`,
  `details.nearest`: the two nearest angles). `wall: <GlobalId>`: the points go off the face of that wall they are
  nearest to by half the run plus `wall_clearance` of the system; the segments along it get `SKT_Mep.Host`, `Along`,
  `AlongEnd`, `Height`, `HeightEnd`, `Offset` (`along_wall` in the reply).
* `add_preset {preset, host, at, mount?}` of a point preset with `mount` (`wall`, `ceiling`, `top`; the palette gives
  each preset its default): `wall` — the back of the element on the face of the wall nearest to `at`, turned to it,
  at the preset's height; `ceiling` — its top under the slab `host`; `top` — its bottom on the top of the element
  `host`. The element is tied to its host (`IfcRelConnectsElements`, `SKT_Place.Host`, `Mount`).
* What stands on a host (mounted elements, runs along a wall) moves with it on `move`, `rotate`, `move_normal`, and the
  runs connected to it follow (`mounted_followed`). `delete` of a host names them in `orphaned_mounted`.
* **Layers in front of a wall** that are elements of their own (`IfcCovering` tied to it with `IfcRelCoversBldgElements`: insulation, facing) go,
  turn, are copied and deleted with the wall and stay on its face when its thickness changes. An opening that comes into the wall, goes along it,
  gets another size or is taken out is one of the layers in the same step. `layers_left` counts those whose shape no opening can be drawn into:
  they stay as they were. `quick_report` of a wall has them in `in_front`: `[{guid, kind, material, thickness}]`, from the wall outwards.
* `move`, `rotate`, `move_normal` of a wall with `drag_joined: true` (the app passes it): the walls whose end stands on
  it get longer or shorter along themselves to meet it (`joined_followed`); their openings stay where they are; an
  opening that would leave its wall refuses the move (`opening_out_of_wall`), a wall that would turn round
  `wall_too_short`.
* `add_slab {space, outline?: inner | axes | outer, thickness?, at?: floor | ceiling}`: a slab by the contour of a
  room (its own faces, the walls' middle lines, their outer faces); `add_covering {space, kind: FLOORING | CEILING,
  thickness?}`: an `IfcCovering` by the room, tied with `IfcRelCoversSpaces`. Both derived (`SKT_Auto.Source` =
  `room_slab` / `room_covering`, `From` = the room, `Outline`): when the room changes, their outline follows
  (`room_parts_redrawn`).
* `duplicate_storey` on a storey `{above?, systems?: same | new, shift_above?, height?, name?}`: the storey once more
  its height above (or under) it, every element with its openings, fillings, parts (bars in its concrete) and ports, connections between copies,
  systems the same or copied, derived links pointed at the copies, rooms found again; `shift_above` raises the storeys
  above. Reply: `storey`, `elevation`, `copied`, `connections`.
* Stairs. The `stair` preset `{start, end | rotation, width?, height?, layout?: straight | l | u, turn?: left | right,
  risers?, going?, norms?: th | ru, max_length?, max_width?}` lays out equal risers for the storey height: as many as
  the fewest risers no higher than the norms' `max_riser` for which a going meets `min_going`, the slope and the step
  rule `2r + g` = 0.60..0.64 m (0.63 aimed at, rounded up to 5 mm); the norms and their sources are in the palette (`stair_norms`). `stair_fit` on a stair takes the same
  parameters (a stair that does not fit: `stair_does_not_fit`, `details.alternatives`: layout, risers, going, plan,
  `breaks`, `params`). `stair_measure {target, norms?}`: `risers`, `treads`, `riser_heights`, `riser_spread`,
  `going`, `going_spread`, `walking_line`, `width`, `height`, `landings`, `plan`, `headroom` (`least`, `at`, `under`: up
  to the first slab, beam, stair, duct, roof or covering, through openings), `arrival` (`free`, `blocked_by`,
  `storey_above`, `slab_opening`), and `not_met` against the norms or `targets_not_set`. The numbers are kept in
  `SKT_Stair` (and `Pset_StairCommon`): `from` is `numbers`. A stair without them, of Sikkatu or of another program, is
  measured by its body and by those of its parts (`IfcRelAggregates`): the level faces that look up are the treads and
  the landings, the height between two of them is a riser; `from` is then `body`, and `layout` may be `winding` (the
  steps turn as they go up: `going` is that of the middle of the flight). `measured: false`: no steps in the body.
  `model_check` judges the stairs that have numbers. A stair arriving at a storey cuts the slab there (`IfcOpeningElement`, `SKT_Auto.Source =
  stair`), as wide as the stair and as long as the headroom of its norms needs over the nosings (without norms: its
  whole plan); made again when it moves or is fitted, gone with it.
* Sections: the cut of a wall of SikkatuCAD whose layers add up to its thickness shows its layers as bands in the
  colour of their kind of material (`view {section}`): structure grey, brick red, timber brown, insulation yellow,
  membrane blue, air and ventilated gaps white, finishes light. `section_bands` (read, no target) gives them for the
  screen: per such wall `guid`, `normal` (world), `edges` and `rgb` — a point `p` of the cut is in layer `k` when
  `edges[k] <= normal · p < edges[k + 1]`; the 3D viewer paints its live section with them.
* `model_check` codes: `space_not_closed` (a free wall end 0.25–1.5 m short of another wall: the width in `msg`; an end
  that stops at a column (its box in plan, `JOIN_TOL`), or that a wall on the same line goes on from across a column,
  is joined: 1.3.5),
  `stair_headroom` (error), `stair_arrival_blocked` (error).
* `build {payload, replace?}` (no target): the whole model in one request — `storeys`, `walls` (`id`), `openings`
  (`wall`: an id or the index of a wall), `rooms` (`point`, `name`), `slabs` (`room` or `points`), `stairs`,
  `elements`, `runs` (presets; `host`, `wall` by wall id). Built by the ordinary actions in one step; an item that
  fails is taken back alone. Reply: `written` (by class), `defaults`, `corrected`, `warnings`, `defects` (`item`,
  `index`, `reason`, `msg`), `checks` (`model_check`, `mep_check` counts). Built elements carry `SKT_Auto.Source =
  build` (`BuildId`); `replace: true` deletes the earlier build first. A large payload is a JSON file of the API
  directory (uploaded like any file): `params: {payload_file: "house.json"}`.
* Notes (BCF 2.1, `NAME.bcf` beside the model file): `notes {status?}`, `add_note {text, title?, author?, guids?,
  camera?: {position, direction, up, fov}, snapshot?}` (`snapshot: true`: a PNG of the note's view with its elements
  lit up, `snapshot.png` of the topic), `resolve_note {guid}`, `delete_note {guid}`; `model_check`,
  `mep_check`, `clash` (one note for one run) and `ids_check` (one for all elements that fail for one reason) with
  `as_notes: true` turn findings into notes (`notes_added`); of the last two, what is noted already is not noted again. A model without a file has no notes
  (`bad_args`). The passport of a save names the notes resolved in the session (`notes_closed`). A topic already in
  the file — of another program or an earlier note — is written back as it was: comments, labels, assignments,
  viewpoints, documents and the project files of the BCF stay; `resolve_note {guid, author?}` changes only its
  `TopicStatus` (`Closed`), `ModifiedDate` and `ModifiedAuthor`. A file of BCF 3.0 is read like one of 2.1 and stays 3.0
  when it is written; `notes_copy {version}` makes a copy in either. The files meet the BCF 2.1 schemas of buildingSMART
  (`markup.xsd`, `visinfo.xsd`, `version.xsd`).

### Elements of any class, ports, systems, runs (stage C10)

Every IFC element class can be made, not only walls and slabs: `classes` lists them with their `PredefinedType`
values, `palette` lists about 60 ready elements (VRF units, tanks, pumps, valves, sanitary ware, fans, grilles,
sockets, furniture, footings, piles, stairs; pipe, duct and cable tray runs) with their geometry, type and ports.
These actions need an IFC4 (or IFC4X3) model: an IFC2X3 one answers `not_supported_for_format` (the embedded parts of the palette go into it too); the read operations
work on every release (IFC2X3 ties ports with `IfcRelConnectsPortToElement`, IFC4 nests them).

Lengths are metres, world coordinates; `at` is `[x, y]` (the floor of the storey plus `elevation`) or `[x, y, z]`;
`rotation` is degrees counter-clockwise seen from above; `storey` is a GlobalId (the first storey by default, see
`storeys`).

| `action` | `params` | What it does |
|---|---|---|
| `add_element` | `class`, `predefined_type?`, `object_type?` (needed by `USERDEFINED`), `name?`, `storey?`, `at?`, `elevation?`, `rotation?`, `shape`, `ports?`, `system?`, `props?` | any element (`IfcElement` and below; openings: `add_opening`). `shape` has one key: `box: {size: [x, y, z], at?}` (standing on its middle), `boxes: [{box: [x, y, z], at}, {cyl: [d, len], at, axis: "x"\|"y"\|"z"}, {side: [[along, up], ...], at, along: [x, y], width}, ...]` (`side`: an outline seen from the side, `width` thick, half of it to each side of `at`), `cylinder: {diameter, height, axis?}`, `extrude: {profile: {rect: [w, d]}\|{circle: d}\|{points: [[x, y], ...]}, height}`, `mesh: {vertices, faces}` (triangles, indices from 0), `segment: {start, end, profile: {circle: d}\|{rect: [w, h]}}` (world points), `sweep: {path, diameter, inner?}` (a disk along a polyline: a bar, a hose), `outline: {points, thickness}` (a slab of any class), `linear: {start, end, width, height, base?}` (standing on the floor along a line), `stair: {start, end, width, height, steps?}`, `type: "<GlobalId of a type>"` (the type's geometry, mapped). `ports`: `[{name?, at, dir?, flow?, kind?, system_type?, diameter?}]` in the element's frame. `props`: `{"SetName": {"Prop": value}}`. Reply: `guid`, `class`, `ports` (GlobalIds), `systems`, `type` |
| `add_type` | `class` (the element class or its type class), `predefined_type?`, `object_type?`, `name`, `shape` (`box`, `boxes`, `cylinder`, `extrude`, `mesh`) | a type with one representation map; place it with `add_element` and `shape: {type: GlobalId}` |
| `add_preset` | `preset` (an id of `palette`) and its fields: `at`, `size?` ([x, y, z]: the preset scaled), `elevation?`, `rotation?`, `name?`, `storey?`, `system?`; a run: as `add_run`; `linear`, `stair`: `start`, `end`, `width?`, `height?`; `outline`: `points`, `thickness?`; `embed`: `host` (the element of concrete), `at` and the numbers of `add_embed` | a ready element with its type (one per preset and size, shared by every element placed from it), its ports and its systems |
| `add_run` | `path` (`[x, y]` at `elevation` above the floor, or `[x, y, z]`), `profile` (`{circle: d}` or `{rect: [w, h]}`), `kind?` (`pipe`, `duct`, `cable_tray`, `conduit`, `auto`), `class?`, `fitting_class?`, `preset?`, `from?` / `to?` (a free port), `from_element?` / `to_element?` (its nearest free port of the run's kind), `snap?` (metres: an end that close to a free port of the same kind joins it), `slope?` (fall per metre of the flat run: 0.02), `bend_radius?` (of the middle line; 1.5 diameters, or one width), `system?`, `system_type?`, `name?`, `storey?` | straight segments with a bend at every corner (a bend is a triangulated `…Fitting` of PredefinedType BEND), two ports on each, every joint connected, the ends joined to `from` and `to` (up or down first, then along). Reply: `segments`, `fittings`, `length` (metres, the middle line), `elements`, `path`, `start` / `end` (`connected_to` a port, or the `free` port of the run), `run` (the id in `SKT_Mep.Run`) |
| `add_port` | target = element: `at`, `dir?` (world), `flow?` (`SOURCE`, `SINK`, `SOURCEANDSINK`), `kind?` (`PIPE`, `DUCT`, `CABLE`, `CABLECARRIER` ...), `system_type?`, `diameter?`, `name?` | one more port, nested in the element |
| `connect` | target = port: `to` (a port of another element), `replace?` | `IfcRelConnectsPorts`; the reply has `gap` (metres between the two), a `warning` when it is over 5 mm, `fit` (`match`, `adapter`, `unknown`, see *How two ports go together*) and `adapter_needed` when the sizes differ. A pair that must not be joined is refused (`system_mismatch`, `port_kind_mismatch`) |
| `disconnect` | target = port | takes its connection away |
| `add_system` | `name`, `predefined_type?` (`IfcDistributionSystemEnum`: `REFRIGERATION`, `DOMESTICCOLDWATER`, `SEWAGE` ...), `long_name?` | an `IfcDistributionSystem` serving the building |
| `assign_system`, `unassign_system` | target = system: `elements` (GlobalIds) | in or out of the system |
| `split_run` | target = a straight segment (`IfcFlowSegment` with two ports): `along` (metres from its start) or `at` (a point, `[x, y]` measured in plan or `[x, y, z]`), `branch_dir?` (world; made square to the segment; default: to the left of it, horizontal), `branch_diameter?` or `branch_profile?` (default: the size of the segment), `branch_flow?` (`SOURCE`, `SINK`) | stage C12.2: the segment is cut in two and a tee (`JUNCTION`, three ports: `Run in`, `Run out`, `Branch`) goes between the halves; the halves keep the connections, the storey, the systems and the `Run` of the segment. The reply has `tee`, `segments`, `branch_port` (free) and `branch` (the port as `ports` shows it). A tee nearer to an end than its leg is refused (`tee_too_close_to_end`, with the end port in `details`) |

The systems of a new element: `system` names one (a GlobalId), `false` none; without it the element joins, for each
system type its ports carry, the one system of that type the model has, a new one when it has none, and none when it
has several (the reply says which in `system_ambiguous`). A port's local Z points out of its element; a run flows along
its path (the start port of a segment is a `SINK`, the end port a `SOURCE`; turned round when the run starts at a port that
takes, stage C12.10). Deleting an element deletes its ports and
their connections; the ports they met stay, free. Nominal sizes are in the property set `SKT_Mep` (`NominalDiameter`,
`NominalWidth`, `NominalHeight`, `Run`, `Section`): the standard sets (`Pset_DistributionPortTypePipe` ...) are checked
against the PSD catalogue, which this build does not carry; `ports` reads both.

| `op` | Parameters | Reply |
|---|---|---|
| `storeys` | | `{storeys: [{guid, name, z}]}`, lowest first; `z` is the world height of the floor in metres |
| `ports` | `guid` (an element or a port) | `{element, total, free, ports: [{guid, name, element, at, dir, flow, kind, system_type, diameter, connected_to, connected_element}], systems}` |
| `trace` | `guid`, `limit?` (5000) | `{start, total, elements: [{guid, class, name, depth}], open_ports, length_by_class, systems, truncated}`: what is reached through connected ports, nearest first |
| `systems` | `members?` | `{systems: [{guid, class, name, predefined_type, elements, members?}]}` |
| `port_at` | `x`, `y`, `z` (metres), `tol?` (0.05), `free?` (true) | `{port: {...as in ports...} \| null, distance, tol}`: the port nearest to the point within `tol`, free ports only unless `free: false` (stage C12.4: where a touch starts or ends a run) |
| `find_route` | `from` or `from_element`, `to` or `to_element`, `preset?`, `profile?`, `system_type?`, `slope?`, `bend_radius?` | up to three ways of a run between two free ports round what is built: `{from, to, system_type, total, routes: [{kind: "short" \| "few_bends" \| "along_walls", path, length, bends, through: [{guid, class, name}]}]}`; see *A run finds its way*. Nothing is written |
| `mep_check` | `tol?` (0.005 m) | `{errors, warnings, counts: {gap, open_port, size_mismatch, no_system, ...}, findings: [{kind, severity, ...}]}`: connected ports more than `tol` apart (errors), open ports, connected ports of different sizes, elements with ports in no system, and the rules of the systems, see *Rules of the networks* |

**Editing a network (stage C12).**

* **The network follows a move** (`move` and `rotate` with `"drag_runs": true`; off by default in the API, on from the
  app's screen). The connections are read from `IfcRelConnectsPorts`. A **fixture** (anything that is no piece of a run) does
  not carry off what it is joined to: each of its branches is laid anew from its port to the nearest thing that stays, a tee
  of a riser or another fixture, with the size, the system and the bends it had, and a drain keeps falling. The reply has
  `laid` (the new branches) and `replaced` (old GlobalId: the new ones); where the bends have no room or a drain no height
  the move is refused (`run_follow_failed`, `details.why`). When a **piece of a run** is moved the shift goes from the moved element through its
  ports to all of the network connected to it: equipment, bends, tees and transitions are rigid (they take the shift
  and pass it on through all their ports); a straight segment takes the part of the shift along its axis at the end that
  got it (it gets longer or shorter) and passes on only the part across it. Where a shift reaches an element by two
  ways (a ring) the element takes the position that fits both (the parts along the segments are free), at most 8 times
  per port. A segment that would be shorter than 1 mm is deleted and its neighbours are connected; one that would turn
  inside out refuses the move (`run_too_short`); a joint left more than 5 mm open refuses it (`run_follow_failed`, the
  ports in `details`). A refused move changes nothing. The reply has `dragged: {moved, stretched, removed}` and lists the
  elements that followed in `changed`; one `undo` takes it all back. Slopes stay as they were: a segment only moves
  across itself or changes length. A segment that is not one extrusion along its own Z (a file of another program)
  moves as a whole.
* **A run finds its way.** `add_run` with `from` and `to` and no `path` goes straight where the way is free. Where it is not,
  a way is looked for (`"route": "auto"`): `short`, `few_bends` and `along_walls` ask for one kind of way, `straight` for none.
  Columns, beams, footings, piles, stairs, doors, windows, equipment and other runs are closed; a wall is passed square to
  it and a slab upright, so that `add_penetrations` can open them. A turn is made only where its bend has room and the
  straight piece between two bends is as long as the system wants it (`min_straight`); a drain never rises. The reply has
  `route: {kind, path, length, bends, through}`. Without a way: `no_route`, with what stands in it. `"as_given": true` lays the
  points of `path` as they are, no upright piece is put between them.
* **Bends without room**: a bend whose radius had to be made smaller is told in the reply of `add_run`:
  `bends_without_room: [{at, room, needed, radius, radius_wanted}]`.
* **Rules of the networks** in `mep_check`, from the numbers that `palette` has for each system: `runs_uphill` (error: a drain
  rises from what drains into it), `slope_too_small` (less than `min_slope` for its diameter), `pair_too_near` and
  `crossing_too_near` (hot and cold water nearer than `pair_spacing`, `crossing_spacing`), `hot_below_cold`,
  `bend_too_tight` (`min_bend` diameters), `piece_too_short` (`min_straight`), `branches_too_near` and `branch_tilted`
  (refrigerant: `branch_spacing`, `branch_tilt`), `fixture_incomplete` (a toilet, a basin, a bath, a shower or a sink without
  the water or the drain that it needs, `missing`). Each names `element` or `elements`, `at` and the numbers. An `open_port` that
  ends on the axis of a pipe of its own system says `on_pipe` and has in `fix` the `split_run` that joins it.
* **`delete` with `"heal": true`** on a piece of a run: when the two ends it leaves face each other on one line and have
  one size, a straight segment joins them (`heal: {done: true, segment, length}`); otherwise `heal: {done: false, why}`.
* **How two ports go together** (`connect`, the ends of `add_run`, `mep_check`): `match` (kind, system and size within
  1 mm), `adapter` (another round size), `incompatible` (a pipe and a duct, two different systems, both `SOURCE` or both
  `SINK`: `port_kind_mismatch`, `system_mismatch`), `unknown` (a port says no system or no size). `add_run` with
  `"auto_adapter": true` puts a transition (`IfcPipeFitting` or `IfcDuctFitting` `TRANSITION`, a cone of about 15° a side,
  at least 50 mm long) between a round end port and a round run of another size (`transitions` in the reply); without it
  the run is made and `adapter_needed` lists the ends. The run flows away from a port that gives (`SOURCE`) and into one
  that takes (`SINK`): its ports are turned round when it starts at a `SINK`. `mep_check` adds `system_mismatch` and
  `port_kind_mismatch` (errors) and `port_size_unknown` (information) for connected ports.
* **A model from SIKKATU**: the first edit of a session that makes a new element (`add_*`, `clone`, `split_run`) in a
  file whose folder has a `folder.json` with `"source": "sikkatu"` has `sikkatu_notice: {reason: "sikkatu_roundtrip",
  msg}`: SIKKATU reads such an element as added or unmapped. The edit is made. A `save` of such a house has `sikkatu:
  {repeats, repeated, listed, edits: [{action, target, name, elements, repeated}], truncated}`: which edits SIKKATU makes
  again by itself (the actions that `repeats` of its `folder.json` names; without the field only the `move` of a wall) and
  which it only lists.

### View

| `op` | Binary | Notes |
|---|---|---|
| `view` | yes | one picture |
| `view_set` | yes | a contact sheet: `set` is `overview`, `plans`, `orbit` or `sections` |
| `mesh_buffers` | yes | geometry buffers for a viewer. With `"bundle": true` one answer for one state of the model: the reply (`rev`, `health`; with `"groups": true` also `groups: {by, storeys, kinds, storey, kind}`, the storeys and kinds of elements, or the layers of a drawing, and the row of every element in them; with `"paint": {...}` also what `paint` answers to that) and the buffers |
| `glb` | yes | the model as a glTF binary (IFC) |

`view` parameters (all optional): `size` `[w,h]`; `camera` `{preset | eye,target,fov}` (presets `top front back
left right iso_ne iso_nw iso_se iso_sw walk`); `section` (see *Cuts*); `filter` `{storey, classes, selector,
hide_guids, isolate_guids, pale_guids}`; `highlight` `[{guids,color}]`; `loads` (see *Loads of a house*); `results` (see *Results of a calculation*); `color_by` (`class`, `storey`, `model`, `none`,
`property:Pset.Name`, `measure:thickness`, `rebar:diameter`, `pour`, `values`; see *Colours by a number*); `scale`; `values`; `no_value`;
`legend` (`false` leaves the legend of a scale out of the picture); `labels`; `want` (`["png"]`, `["ids"]`, both); `fit` (see §4). `axes` (a model: `true` or `false`; the axes of the building, `IfcGrid`, are drawn by themselves in a view straight from above). `lineweights` (a drawing: `true` draws the lines with their weight, one pixel per 0.25 mm, up to eight; `false`, a line is one pixel; default `true` since stage C24, as the screen of the app draws them).

**Colours by a number.** `color_by` `"property:Set.Name"` paints the elements by a property or a quantity
(`"property:*.Name"` takes it from any set), `"rebar:diameter"`, `"rebar:steel"`, `"rebar:position"` or `"rebar:face"` the bars of a model and leaves the concrete as a shadow, `"pour"` what is poured at one go (a label is the number of `pours`, `4 + 5` an element that is poured in two, `joint` the construction joints), `"measure:<size>"` by a size measured as `takeoff` measures it (`length`,
`area`, `volume`, `thickness`, `width`, `height`, `diameter`), and `"values"` by numbers or texts that come with the
request: `"values": {"<GlobalId>": 0.83, ...}` (at most 200 000). Texts have a colour each, the eleven most frequent ones. Numbers have
a **scale** of a few steps. It is there by itself for a size, for `values`, for a property with more than eleven
different numbers and for one that says how much of its strength an element uses; `"scale": true` asks for it and `false`
switches it off. An object says how it is to be:

| `scale` | |
|---|---|
| `title`, `unit` | texts for the head of the legend; otherwise the name of the property and its unit |
| `limit` | a number above 0. The steps end at 0.5, 0.7, 0.9 and 1.0 of it, what is near it is amber and what is above it is red. A `use_of_strength` property has the limit 1 by itself (100 when its numbers are percent); `false` takes it away |
| `breaks` | the borders of the steps, 1 to 10 numbers, each larger than the one before |

A border belongs to the step below it: with the limit 1 an element that uses exactly 1.0 is within it. Without
`limit` and `breaks` up to seven different numbers have a colour each; more of them have steps with round borders, and
when a few large ones would leave the others in one step, the borders follow the numbers. In every scale a larger number
is darker, and people who do not see red or green can tell the steps apart.

The reply has the steps in `legend` (`{color, label, count, from, to}`; `from` and `to` are `null` where a step has no end)
and in `scale` what they are: `{title, unit, count, min, max, sum, mean, limit, over, breaks, smallest, largest}`; `over` is
how many are above the limit, `smallest` and `largest` are GlobalIds. Elements without a number are a shadow that hides
nothing, so that a beam inside a wall is seen: `no_value` is `pale` then, and `grey` otherwise; `hide` leaves them out.
`filter.pale_guids` makes a shadow of any elements. A shadow is not in `ids` and `pick` does not answer it.

```sh
cadtool call model.ifc '{"op":"view","color_by":"property:SKT_Analysis.Utilization","camera":{"preset":"iso_sw"}}' --out frame.bin
```

**Cuts.** `section` is a plane, or a list of at most three of them; what is left lies on the kept side of every one.
`{"axis":"z","at":1.2}` keeps what is below 1.2 m (`"keep":"above"`: what is above). `{"normal":[1,0.6,0],"at":4}` is a
plane turned any way: `at` is its distance from the origin along the normal, `below` keeps the side that the normal points
away from. A horizontal and an upright plane together open a corner of the house. The cut faces of walls show their layers.
Without a `camera` the picture looks at the cut.

**Linetypes (stage C24).** A line of a drawing is drawn with the dashes of its linetype, as the screen of the app draws
it: the lengths of the pattern (drawing units × `$LTSCALE` × the linetype scale of the entity) on the screen, a dot two
pixels long. The dashes run on across the corners of a polyline. A pattern whose period would be shorter than 14 pixels
at the scale of the picture is drawn solid (it would be a grey line), and so is a line that would need more than 20 000
dashes. Hatch lines are always solid.

The binary reply is a **bundle**: repeated `[u32 length, little endian][bytes]`. Part 0 is JSON, then the PNG,
then (when asked for) the raw id buffer: one `u32` per pixel, `0` = background, otherwise index + 1 into the
`ids` table of the JSON. Over HTTP use `POST /call-bin?part=png` (or `json`, `ids`) to get a part directly.

---

## 3. Transports

### A. `cadtool` (command line)

`cadtool` is the code of the app without Android: a host command-line program. `cadtool call FILE 'JSON'`
runs any operation on a file, the JSON reply goes to stdout:

```sh
cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}'
cadtool call plan.dwg     '{"op":"bbox"}'
cadtool view FZK-Haus.ifc --preset iso_ne --size 1024x768 --out house.png
cadtool view plan.dwg --fit all --out whole.png
cadtool edit FZK-Haus.ifc '{"target":"2XPyKWY018sA1ygZKgQPtU","action":"move","params":{"dx":0.5}}' --save moved.ifc
cadtool edit plan.dwg '{"edits":[{"target":"2F","action":"set_layer","params":{"layer":"NEW"}}]}' --save plan.dxf
```

`cadtool` keeps no session between runs, so `cadtool edit FILE 'JSON' --save OUT` makes the edit (or
`edit_batch` when the JSON has `"edits"`) and saves in one run; `--overwrite` writes over FILE, `--allow-loss` and
`--no-validate` pass the options of §2.

Run `cadtool` without arguments for the list of commands. Exit status 0 = ok, 1 = the operation failed,
2 = wrong usage.

Binaries are built by the `cadtool` workflow of the repository (GitHub Actions → Artifacts):
`cadtool-linux-x86_64` and `cadtool-linux-aarch64`. The aarch64 one is for PRoot/Debian on the phone.
Both link glibc 2.35 or older, so they run on Debian 12 and Ubuntu 22.04 or newer.

### B. Intent

Switch on **Settings → API for agents → Accept Intent calls** and copy the token.

```sh
am broadcast -n com.sikkatu.sikkatucad/.ApiReceiver \
    -a com.sikkatu.sikkatucad.action.CALL \
    --es token "$TOKEN" \
    --es op '{"op":"find","path":"/sdcard/Android/data/com.sikkatu.sikkatucad/files/api/FZK-Haus.ifc","selector":"IfcWall","limit":3}' \
    --es reply_path reply.json
```

Extras: `token` (required), `op` (the JSON request), `reply_path`, `reply_png`.

* The reply is the **broadcast result**: result code = the HTTP-like status (200 = ok), result data = the JSON.
  `am broadcast` prints both.
* With `reply_path` the reply is also written to that file. A plain name means the API directory; an absolute
  path is used as it is. The write is atomic (a `.tmp` file, then a rename), so a reader never sees half a file.
* With `reply_png` the picture of `view` / `view_set` is written to that file, and the JSON goes to the reply.
* A reply longer than 150 000 characters goes to the file only (`in_file_only: true`); give `reply_path`.
* Name the **component** (`-n ...`): Android does not deliver an implicit broadcast to a receiver declared in the
  manifest.
* A broadcast must be answered within about a minute; use HTTP for long jobs (a `view` of a huge model).
* If the app was force-stopped, Android delivers nothing until the app is opened once.
* Files: the app reads only what Android lets it read. `adb push model.ifc
  /sdcard/Android/data/com.sikkatu.sikkatucad/files/api/` works from a PC; Termux cannot write there on
  Android 11 or newer. Use HTTP to upload from Termux or PRoot.

### C. HTTP

Switch on **Settings → API for agents → HTTP**. The app shows a notification while the server runs (it is a
foreground service, so it keeps running with the screen off). Switch it off when you do not need it.

The server listens on `127.0.0.1` only, so it cannot be reached from the network. PRoot shares the network of
the phone, so an agent inside PRoot reaches it at `http://127.0.0.1:8765`.

| Request | Meaning |
|---|---|
| `GET /health` | liveness check, `{"ok":true,"api":1,"version":"...","build":"..."}`, **no token needed** |
| `POST /call` | body = the JSON request, answer = the JSON reply |
| `POST /call-bin[?part=json\|png\|ids]` | binary reply of `view`, `view_set`, `mesh_buffers`, `glb`; an operation that changes something is not carried out here (`bad_args`) |
| `PUT /files/NAME`, `PUT /files/FOLDER/NAME` | upload a file (up to 64 MB) into the API directory |
| `GET /files/NAME`, `GET /files[?folder=FOLDER]` | download, list (with `sha256`) |
| `DELETE /files/NAME` | delete |

Everything except `/health` needs the header `Authorization: Bearer TOKEN`; without it the answer is **401**.
A request whose `Host` header is not `127.0.0.1`, `localhost` or `[::1]` is refused with 403 (a web page cannot
reach the server through a name it controls).

```sh
TOKEN=...   # copy it from the app
H="Authorization: Bearer $TOKEN"
curl -s http://127.0.0.1:8765/health
curl -s -H "$H" -T FZK-Haus.ifc http://127.0.0.1:8765/files/FZK-Haus.ifc
curl -s -H "$H" -d '{"op":"find","file":"FZK-Haus.ifc","selector":"IfcWall","limit":3}' \
     http://127.0.0.1:8765/call
curl -s -H "$H" -d '{"op":"view","file":"FZK-Haus.ifc","camera":{"preset":"iso_ne"},"size":[1024,768]}' \
     'http://127.0.0.1:8765/call-bin?part=png' -o house.png
```

Limits: one request per connection, 4 requests at a time (the next gets 503 and `Retry-After`), request body
1 MB, upload 64 MB, 512 files and 1 GiB in the API directory, request head 16 KB, 30 s without data closes the connection.

---

## 4. The picture of a huge drawing: `fit`

Some drawings hold a few objects millions of units away from the rest (a stray block, a leftover point).
Fitting the camera to the full extents would make the real drawing a few pixels wide. So `view` and
`view_set` **fit to the main part** by default:

* it ignores the outer 2 % of the points on each side of each axis and adds a 10 % margin;
* it does this only when the full box is more than 8 times wider (diagonal) than that main part;
* the elements are not removed: they stay in the scene, the camera just frames the main part and whatever you
  `highlight` (a highlighted element is always inside the frame).

The reply says what happened, in `fit`:

```json
"fit": {"mode": "core", "bbox": [...], "full_bbox": [...], "hidden_elements": 5}
```

`mode` is `"core"` (fitted to the main part), `"all"` (the full extents). `hidden_elements` counts the elements
that lie wholly outside the picture. When elements are cut off the picture says so at the bottom left
("ZOOMED TO THE MAIN PART: N FAR OBJECTS OUT OF FRAME").

Send `"fit": "all"` to get the honest full extents. Any value other than `"auto"` and `"all"` is `bad_args`.
The preset cameras (`top`, `iso_ne`, ...) use the fitted box; an explicit `eye`/`target` camera is used as you give
it. A request with `isolate_guids` is not fitted either: what you isolate is what you want to see.
`bbox` reports `core_bbox` and `far_elements` for the same purpose.

---

## 5. Files

* The **API directory** is `Android/data/com.sikkatu.sikkatucad/files/api/` (`getExternalFilesDir("api")`, or the
  app's private `files/api` where external storage is missing). The settings screen shows its path.
* A `"file"` in a request is `NAME` or `FOLDER/NAME` in this directory. Each part is 1 to 100 characters from
  `A-Z a-z 0-9 . _ -`, starting with a letter or digit; there is **one** folder level. Anything else with a `/`,
  and `..`, is `bad_args`.
* A model may be packed as `.ifczip`, an archive with one IFC file in it: it is opened as it is, and written as one when the name to save under ends so.
* The app deletes **loose** files older than 24 hours from this directory when it starts the API. A **folder** goes
  whole when the newest file in it, in its own folders too, is older than **30 days** (one new file keeps all the
  others); a folder without a file goes when it is that old itself. A folder with the person's own work stays: saved
  edits (`NAME.edited.EXT`, `NAME.edited-2.EXT` ...), a sketch sent to Sikkatu (`sketch.dxf`), an answer to a sheet of
  plans (`NAME.answer.json`), notes on a model (`NAME.bcf`). `DELETE` removes a file; the last file of a folder takes the folder with it.
* `save`, `save_as_dxf` and `save_as_dwg` write into this directory (see the save rules in §2); fetch the result
  with `GET /files/NAME` or `adb pull`. The app removes a `NAME.partial` that a failed save left behind with the
  other old files.

### Exchange folders

A program that publishes several files that belong together (a model, its drawings, a note) puts them in a folder
of the API directory: `PUT /files/house-1/model.ifc`, `GET /files/house-1/model.ifc`, `DELETE /files/house-1/model.ifc`
and `"file": "house-1/model.ifc"` in `/call` work as for a loose name. A folder is made by the first `PUT`.

`GET /files` lists everything, `GET /files?folder=house-1` one folder:

```json
{"ok":true,"data":{"dir":"…","files":[
  {"name":"house-1/model.ifc","bytes":1234567,"mtime_ms":1765100000000,"sha256":"…"}]}}
```

`sha256` is that of the content; the app keeps it by (size, modification time), so a list does not read an
unchanged file again. `house-1/folder.json` is a name like any other; the app shows its `title` as the heading of
the folder when it reads as `{"title": …, "source": …, "published_at": …}` (other fields stay as they are).
Limits: 64 MB a file, **512 files and 1 GiB** together; one more is `409 io`.

**Save next to the source.** An edit of `house-1/model.ifc` saved with
`{"op":"save","session":N,"file":"house-1/model.edited.ifc","passport":true}` leaves `model.edited.ifc` and
`model.edited.json` (the passport, above) in the same folder. The program that published the model reads the pair
and checks `source.sha256` against what it has.

**An answer to a sheet of plans.** The app knows the sheet of `plan.generate` and `plan.from_sketch` of Sikkatu
(`variants.dxf`) by its texts, in every language of Sikkatu: on the layer `TITLE` one names the run (`plan-` and 12
hexadecimal digits) and the largest ones that name a variant (`c1` ... `c9`) head the columns; the captions of the storeys
are the texts larger than the explanations that have texts of the layer `ROOM` under them. The person gives stars,
chooses a variant and writes remarks, also at a place of the plan. "Send the answer" writes `NAME.answer.json` beside
`NAME.dxf` (`house-1/variants.dxf`: `house-1/variants.answer.json`), whole or not at all; another answer replaces it.
A sheet that did not come through an exchange folder asks for the folder, or goes to any app as text and as this file:

```json
{"format": "sikkatucad-answer", "version": 1,
 "sheet": {"name": "variants.dxf", "sha256": "…"},
 "run": "plan-ccabff890268", "choice": "c2",
 "variants": [{"id": "c1", "score": 3, "remark": null}, {"id": "c2", "score": 5, "remark": "…"}],
 "notes": [{"variant": "c2", "storey": 1, "near": "Kitchen", "at": [23500, -12000], "text": "…"}],
 "text": "…", "language": "en", "time": "2026-12-22T17:11:09Z", "app": "1.5.0"}
```

`run` and `choice` are the `run` and the `candidate` of Sikkatu's `plan.apply`; `choice` is `null` when the person chose
none. `score` is 1 (bad) to 5 (good) or `null`; every variant of the sheet is listed. `at` is the place on the sheet, in
its units, `near` the name of the room whose caption is the nearest there, `storey` the number in the caption of the
storey (both may be `null`). `text` says all of it in sentences, in the `language` of the app. `sheet.sha256` is that of
the sheet that was answered (empty when the file has changed since the app read it): a program compares it with the sheet
it published. A field that is not known is to be
passed over; a change that old readers cannot take has another `version`.

**`show`.** `{"op":"show","file":"FOLDER/NAME","select":"GlobalId or handle","highlight":["…"],"isolate":["…"]}`
asks the app to show an element. `color_by` with what belongs to it (see *Colours by a number*) opens the model in these
colours, with their legend on the screen; `values` holds at most 5000 elements here. `loads` (see *Loads of a house*) opens the loads of the
house over the model, `results` (see *Results of a calculation*) what its calculation says. The file must exist (`not_found`). When the screen of the app is on, the reply is
`{"shown":true}` and the screen takes the request; when it is not, the request waits (the latest one for each
folder, at most 64) and the reply is `{"shown":false,"pending":true}`. **Nothing is started and no notification is
made**: the person finds the mark in the app. The queue is in the app's process and is lost with it.
`show_pending`, `show_take` and `ui_state` are the app's own side of this queue (the screen reads it and tells
that it is on); they are `forbidden` on HTTP, and `cadtool` and the Intent transport, which may name paths, accept them.

**What the app does with it.** While one of its screens is on, the app polls the queue (about every 0.8 s) and opens the
file of the newest request in the main screen or the 3D viewer, with `select` selected (a GlobalId in a model, a handle
in a drawing). In the 3D viewer `isolate` keeps only those elements and `highlight` paints them (red by default) and
dims the rest; both go into `mesh_buffers` as `filter.isolate_guids` and `highlight`, and the button "Whole" removes
them and returns the whole model. In a drawing (stage C26) `highlight` and `isolate` name GlobalIds that the entities carry in the extended data of `SKT`
(`guid:<GlobalId>`, rule 9 of the sheets of Sikkatu), or handles: `isolate` keeps only those entities bright and makes
the rest faint, `highlight` draws them with a coloured halo; a bar names how many and its button "Show all" returns the
whole drawing. `select` still selects one.
The screen "Inbox" (Settings, and a small button with the number of marked files in the header while there are any)
lists the folders, newest first, and marks what is new, what changed since it was opened, and
what a program asked to show while the screen was off. A file of a folder is opened where it lies, not copied, so the
passport of an edit names the real file. The button "Save" writes `NAME.edited.EXT` and its passport `NAME.edited.json` into
the same folder (the source stays as it was). Edits saved there earlier, when the file was open another time, are not
written over: the new ones go beside them as `NAME.edited-2.EXT`, `NAME.edited-3.EXT` ..., each with its passport. A
program that takes the edits back looks at every passport `NAME.edited*.json` of the folder: `saved.at` says which is the
newest, `source.sha256` which version of the file it was made from.

**Results of a calculation.** Two ways to show which beam carries the most:

- In the model: the property `Utilization` (`IfcRatioMeasure`, 1.0 is the limit) in a set of its own on every calculated
  element, `SKT_Analysis` for SIKKATU. The app finds it by its name and offers it first (panel "View", "Utilization").
- Beside the model, when it is not written anew: `{"op":"show","file":"house-1/model.ifc","color_by":"values",
  "values":{"<GlobalId>":0.83, ...},"scale":{"title":"Utilization","limit":1}}`.

Any other number works the same way (a moment, a deflection, a settlement), with a `unit` and without a `limit`.

The loads themselves come as a file beside the model, `NAME.loads.json`, and the results of the calculation as `NAME.results.json`:
the app finds them and shows them over the model (see *Loads of a house* and *Results of a calculation*).

**A file replaced while it is open.** A program may `PUT` a new version over a file that the person has open in the
main screen. The app watches that file (`status`: `source_sha256`, `disk_changed`): when the hash differs and the
person has no unsaved edits, it reads the file again quietly (zoom, pan, layers and the selected element stay); when
there are edits, a bar asks "Open new version" (the edits are lost) or "Keep mine" (the passport of the later save
keeps the `source.sha256` of what the session read at the start). A file younger than 0.7 s is left alone (it may still
be written), and an unreadable file leaves the old session open. The 3D viewer (stage C26) watches the file it was
opened from in the same way: a new version is read again quietly when there are no unsaved edits, otherwise a dialog
asks "Open new version" (the edits are lost) or "Keep mine" (the passport of the next save says which version the edit
started from).

**Show in model.** For an element of a drawing from an exchange folder that carries a GlobalId, the panel offers "Show in
model" when an `.ifc` of the same folder contains that GlobalId; it opens the 3D viewer on that element.

---

## 6. Security

* Off by default. The token (256 random bits) is made on first use, kept in the app's private storage, excluded
  from Android backups, and can be replaced in the settings; the old one stops working at once.
* A second token, only for reading (C18.7), can be made and revoked in the settings. With it every op that changes
  something (`edit` and `edit_batch` without `dry_run: true`, `undo`, `redo`, `apply_texts`, `save*`, `new_ifc`,
  `new_dxf`, `palette_add`) answers `403 forbidden` (`reason: read_only_token`), and `PUT` and `DELETE` of files are
  refused; reading, checks, pictures and downloads work. `close` refuses a session with unsaved edits in the same way,
  and `close_all` leaves such sessions open. The list of write ops is `WRITE_OPS` in `rust-bridge/src/api_global.rs`.
* The HTTP server binds `127.0.0.1` only. The token is compared in constant time. The `Host` header is checked.
* A leaked token lets a program on the same phone read and write files in the API directory and read the models
  it opens. It cannot read other files: HTTP accepts no absolute paths, and the Intent transport reads only what
  Android lets the app read.
* The app declares the `INTERNET` permission because Android requires it to open a listening socket, even on
  `127.0.0.1`. The app makes no outgoing connection.
* Foreground service type `dataSync` (Android 15 and newer limit such a service to about 6 hours in 24; switch it
  on again when it stops).

## 7. Troubleshooting

| Symptom | Cause |
|---|---|
| `Connection refused` | the HTTP switch is off, or the app was force-stopped; open the app |
| `401 unauthorized` | token missing or replaced; copy it again |
| `403 disabled` (Intent) | the Intent switch is off |
| `403 forbidden` (HTTP) | the `Host` header is not `127.0.0.1` / `localhost` |
| `404 not_found` for a file | the file is not in the API directory; upload it (`PUT /files/NAME`) |
| `400 bad_args`, "4 sessions are open" | four sessions made by `open` are in use; `close` one |
| `422 not_supported_for_format` | the operation does not apply to this file kind (§2 tables) |
| port in use | change the port in the settings |
| the server stops overnight | the phone's battery saver closed it; exclude the app from battery optimisation |

---

## 8. Use as a Rust library

A Rust program (a CLI tool, a server, another CAD application) can use the same core without Android: the JNI part
of the crate sits behind the feature `android`, which is on by default, so a library user turns it off.

```toml
[dependencies]
cadbridge = { git = "https://github.com/sikkatu/SikkatuCAD", rev = "<commit>", default-features = false }
```

```rust
let (status, body) = cadbridge::api_global::call(
    r#"{"op":"find","path":"/data/house.ifc","selector":"IfcWall","limit":5}"#,
    true, // true: an absolute "path" is accepted
);
// status is the HTTP status (200, 400, 404, 422 ...); body is the JSON text
// {"ok":true,"data":{...}} or {"ok":false,"error":{"code":"...","msg":"..."}}
```

* The reply is always the envelope above, whatever the operation; the operations are the ones in §2. With
  `allow_path` set to `true` the request may name a file by an absolute `"path"`; with `false` only `"file"`, a
  plain name in the API directory (`api_global::set_dir`), is accepted.
* At most **4 sessions** stay open. A request that only names a file opens a session by itself; when the limit is
  reached the least recently used of those is closed. A session made by `open` is closed by `close` or `close_all`;
  one that was edited is never closed to make room.
* `mesh_report` (IFC) answers `totals: {products, ok, empty, failed, triangles}`; `verdict` is present only when
  the run found a problem.
* Binary operations (`view`, `glb` ...) use `api_global::call_bytes`; an empty result means a failure, and `call`
  with the same request tells why.
* The licence is AGPL-3.0-or-later: a program that links the crate is a derivative work.
