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
{"ok": true,  "data": { ... }}
{"ok": false, "error": {"code": "not_found", "msg": "no such file: FZK-Haus.ifc"}}
```

### Which file or session

* `"file": "NAME"`: a plain file name in the **API directory** (see §5). The first request that names a file
  opens it; the next ones reuse it. At most **4** files stay open; the least recently used one that was opened
  this way is closed to make room. A file that changed on disk is opened again.
* `"session": N`: a session made by `{"op":"open","file":"NAME"}`. Sessions made by `open` are never closed
  behind your back; close them with `{"op":"close","session":N}` (or `{"op":"close_all"}`).
* `"path": "/absolute/path"`: only the **Intent** transport accepts it (and only a path the app is allowed to
  read). HTTP refuses it: upload the file instead.

### Error codes

| `code` | HTTP | Meaning |
|---|---|---|
| `bad_args` | 400 | missing or wrong parameter, unknown `op`, bad selector, a name that is not a plain name |
| `unauthorized` | 401 | no or wrong token |
| `disabled` | 403 | the transport is switched off in the app |
| `no_session` | 404 | no `session` and no `file` in the request, or the session does not exist |
| `not_found` | 404 | no such file, no such element, nothing matches |
| `not_supported_for_format` | 422 | the operation does not apply to this kind of file (for example `tree` on a drawing) |
| `model_broken` | 422 | the file cannot be read, or its geometry is damaged |
| `io` | 500 | reading or writing a file failed |
| `internal` | 500 | a bug; the message tells where |

Other 4xx/5xx codes (405, 409, 411, 413, 503) come from the HTTP server itself and carry the same JSON error.

---

## 2. Operations

`IFC` = IFC model, `DWG` = DWG or DXF drawing.

### Session

| `op` | Parameters | Reply (`data`) | IFC | DWG |
|---|---|---|---|---|
| `health` | | `{api, version, sessions, max_sessions}` | yes | yes |
| `open` | `file` | `{session, format, file, auto, reused}` | yes | yes |
| `sessions` | | `{sessions: [{session, format, file, auto}]}` | yes | yes |
| `close` | `session` | `{closed}` | yes | yes |
| `close_all` | | `{closed: [ids]}` | yes | yes |
| `info` | | what is in the file (IFC: schema, classes, storeys, unit; drawing: units, layers, entity classes, bounds, warnings) | yes | yes |
| `save` | `file` | writes the file in its own format into the API directory | yes | yes (DXF as DXF, DWG as DWG) |
| `save_as_dxf` | `file` | writes a DXF | no | yes |
| `save_as_dwg` | `file` | writes a DWG (**experimental**; check the result in a CAD program) | no | yes |

`file` of a save operation is the **output** name; name the input by `session`, because a request that holds
both `session` and `file` uses the session for the input.

### Read

| `op` | Parameters | Reply | IFC | DWG |
|---|---|---|---|---|
| `scene` | | the flat list of drawable elements | yes | yes |
| `tree` | | spatial tree: project, site, building, storeys, elements | yes | no |
| `get` | `guid` | all attributes, properties and quantities of one element | yes | no |
| `find` | `selector`, `limit` (default 1000) | `{total, returned, items:[{guid, class, name, ...}]}` | yes | no |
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

### Check

| `op` | Parameters | Reply | IFC | DWG |
|---|---|---|---|---|
| `validate` | | structure problems of the model | yes | no |
| `mesh_report` | `detail`: `"problems"` | how many products meshed, which failed, `bbox_m`, verdict | yes | no |
| `units_report` | | the unit and the real size in metres, with a verdict | yes | yes |

`units_report` verdicts: `ok`; `suspect_units` (IFC: the model is below 1 m on every axis or above 10 km on one;
drawing: the main part of the drawing is below 1 cm or above 100 km on its long side; the unit of the file is
probably wrong); `model_broken` (IFC: more than 5 % of the products failed to mesh); `no_units` (drawing without
a length unit); `no_geometry`. `hint` explains the verdict in words. For a drawing the size is measured on the
main part (see §4), `extent` is the full extents and `core_extent` the main part (`null` when there are no far objects).

### View

| `op` | Binary | Notes |
|---|---|---|
| `view` | yes | one picture |
| `view_set` | yes | a contact sheet: `set` is `overview`, `plans`, `orbit` or `sections` |
| `mesh_buffers` | yes | geometry buffers for a viewer |
| `glb` | yes | the model as a glTF binary (IFC) |

`view` parameters (all optional): `size` `[w,h]`; `camera` `{preset | eye,target,fov}` (presets `top front back
left right iso_ne iso_nw iso_se iso_sw walk`); `section` `{axis,at,keep}`; `filter` `{storey, classes, selector,
hide_guids, isolate_guids}`; `highlight` `[{guids,color}]`; `color_by` (`class`, `storey`, `model`, `none`,
`property:Pset.Name`); `labels`; `want` (`["png"]`, `["ids"]`, both); `fit` (see §4).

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
```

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
| `GET /health` | liveness check, `{"ok":true,"api":1,"version":"..."}`, **no token needed** |
| `POST /call` | body = the JSON request, answer = the JSON reply |
| `POST /call-bin[?part=json\|png\|ids]` | binary reply of `view`, `view_set`, `mesh_buffers`, `glb` |
| `PUT /files/NAME` | upload a file (up to 64 MB) into the API directory |
| `GET /files/NAME`, `GET /files` | download, list |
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
1 MB, upload 64 MB, 64 files in the API directory, request head 16 KB, 30 s without data closes the connection.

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
* A `"file"` in a request is a plain name in this directory: 1 to 100 characters from `A-Z a-z 0-9 . _ -`,
  starting with a letter or digit. Anything with a `/` or `..` is `bad_args`.
* The app deletes files older than 24 hours from this directory when it starts the API.
* `save`, `save_as_dxf` and `save_as_dwg` write into this directory; fetch the result with
  `GET /files/NAME` or `adb pull`.

---

## 6. Security

* Off by default. The token (256 random bits) is made on first use, kept in the app's private storage, excluded
  from Android backups, and can be replaced in the settings; the old one stops working at once.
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
