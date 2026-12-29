# SikkatuCAD for an agent: how to work

The operation `guide` returns this text. The full reference is [API.md](API.md).

## 1. Start

1. `{"op":"health"}`: the API answers, its level and version.
2. A model: `{"op":"open","file":"NAME.ifc"}` for a file of the API directory, or
   `{"op":"new_ifc","name":"House","units":"m","storeys":[{"name":"Level 1","elevation":0}]}` for a new one. Keep the
   `session` of the reply and send it with every request.
3. What is there: `summary` first (storeys with their elements by class, systems, the findings of the checks by
   code, the file), then `find` and `get`. Also `palette` (the ready elements), `classes` (every element class).
4. A long reply comes in pages: `truncated: true` and `next` (send it as it is for the rest); `bytes` is the size.
5. `sessions` with `screen: true` is what the person has open on the tablet: your edit there is on their screen at
   once, and `close` leaves it open.

## 2. Edit with the actions that know the meaning

* Use `add_wall`, `add_door`, `add_window`, `add_slab`, `add_preset` (an element of the palette with its type and
  ports), `add_run` (a pipe or duct with its bends, between ports), `connect`, `add_system`, `assign_system`.
* Do not build these by hand with `set_attr`, `set_prop` or `add_element`: the actions write placements, types,
  ports, connections and systems the way other programs read them.
* Lengths are metres (or a text with its unit: `"1800 мм"`, `"1,8 m"`), angles degrees.
* Walls join by themselves: draw each wall from end to end (`justify` says which line you drew: `axis`, `left` or
  `right` face) and give `type` (a wall type of the palette, a starting point) or `layers` (any materials, thicknesses
  in metres) when the build-up is known; change it later with `set_wall_layers`. Cut a wall with `split_wall`, not by
  deleting it and drawing two.
* Rooms: `spaces_detect {storey}` reads them from the walls; `add_spaces {storey}` makes them as spaces, which follow
  the walls afterwards. Where rooms are open to each other without a wall, `add_boundary` first. `quick_report {guid}`
  gives the numbers of one wall, room, slab or run.
* How much of everything: `takeoff {storey?, kinds?, waste?}` is the bill of quantities (counts, lengths, areas and volumes
  by type, material and size); `waste` in percent adds what has to be bought; `format: "csv"` gives it as a table.
* What changed: `compare {with: {file}}` tells what a model or a drawing has that an older version had not, one entry for
  one edit (`with` lists what followed from it); `compare {with: {saved: true}}` is what this session did to its file.
* Openings for pipes and ducts through walls and slabs: `add_penetrations` (the gap of each system comes from the
  palette; `merge: true` joins openings closer than twice the larger); they follow the run when it moves.
  `penetration_table` (`format: "csv"`) is the list for the factory, in the columns of SIKKATU.
  Water, sewage and refrigerant get sleeves (PVC-U pipes of the palette); `wall_sheets` gives the factory a DXF sheet
  of each wall with its openings, sleeves, marks and dimensions.
* A whole model from a description: `build {payload}` (storeys, walls, openings, rooms, slabs, stairs, elements,
  runs) answers what it wrote, filled in, moved and could not build (`defects` with `reason`); fix the payload and
  repeat with `replace: true` until `defects` is empty.
* Stairs: the `stair` preset with `norms` (`th`, `ru`) and `layout` (`straight`, `l`, `u`); `stair_measure` says what
  the norms miss; `stair_fit` changes the layout. Elements on a wall: `add_preset {host, at}`. Runs along a wall:
  `add_run {wall}`. Copy a storey with `duplicate_storey`.
* Leave notes for the people with `add_note {text, guids}` (BCF beside the model), on a drawing with `add_note {text, at:
  [x, y], shapes: [{kind: "cloud", points: [[x0, y0], [x1, y1]]}]}`. The people answer there with photographs and spoken words:
  read `notes`, fetch a file with `note_file`, answer with `edit_note {guid, comment}` and close it with `status: "resolved"`.
* Words for people (`palette`, `add_wall`, `add_spaces`, `wall_sheets`) come in the language of `lang`: `en`, `ru`,
  `zh`, `es` (the Spanish of Mexico: *Espacio 1*, *Alzado del muro*) or `th`. The replies of the API, its refusals and codes
  stay in English: they are the contract.
* A house sketch for Sikkatu (a drawing, not a model): `{"op":"new_dxf","template":"house_sketch"}`, then one `edit`
  with `"action":"sketch_add"` per part (`item`: `plot`, `room` with `kind` and `name`, `door`, `window`, `stair`,
  `entry`, `north`; millimetres), then `{"op":"sketch"}` until `ok` is `true` and `issues` hold no warnings you can
  fix, then `save_as_dxf`. A sketch of another program in the wrong units (`sketch-units-suspect` with
  `data.suggest_insunits`) takes those units with `"action":"set_units"`, `params` `{"insunits": <code>}`. Rooms go along the axes of their walls; a door or window goes on the nearest side of a room.
  Move, turn, mirror, copy or delete a room with `"with_parts": true` in `params`: its name, doors and windows go along.
  `"action":"sketch_name"` renames a room (`target` its outline), `"action":"sketch_copy_storey"`, `params`
  `{"from": 1, "to": 2}` starts the next storey from this one.
* The person answers a sheet of plans (`variants.dxf` in an exchange folder) in the app: look for `variants.answer.json`
  beside it (`GET /files?folder=...`). `choice` is the variant to build, `variants[].score` 1 to 5, `notes` what to change
  and where; the format is in `API.md`, *Exchange folders*.
* Which beam carries the most, which walls are thick: `view` with `"color_by":"property:Set.Name"`, `"measure:thickness"`
  or `"values"` and `"values": {"<GlobalId>": 0.83, ...}`, and `"scale":{"title":"Utilization","limit":1}`. Numbers come
  in steps, `legend` and `scale` of the reply tell them, elements without a number are a shadow. `color_options` lists
  what a model can be coloured by. `show` with the same fields opens the model so on the person's screen.
* `section` cuts across an axis or along any `normal`, up to three planes at once: `[{"axis":"y","at":4},
  {"axis":"z","at":2.5}]` opens a corner of the house.
* Pictures of drawings (`view`) show linetypes with their dashes and the lineweights, as the screen of the app does;
  text stands where the file puts it.
* Saving: `save_as_dxf` / `save` to another name is a copy (`copy: true`): `unsaved` stays `true` while the source
  file lacks the edits. Before closing a session, save over the source (`"overwrite": true`) or keep the copy's name.
* A model from Sikkatu or another program: `{"op":"take_over_walls"}` first, then walls join, follow a moved wall
  (`move` with `"drag_joined": true`) and take `set_wall_layers` and `split_wall`; read `left` for the walls that
  stay as they were and why.
* A drawing with paper sheets: `{"op":"layouts"}` names them with the scales of their viewports; `{"op":"scene",
  "layout":"A3"}` is the sheet in paper units. Edit the model, not the sheet.
* A drawing for the printer: `save_as_pdf {scale: 50, paper: "A4", tiles: true}`, its own sheets with `sheets: "all"`, the notes
  with `notes: true`. A metre at 1:50 is 20 mm on that paper. `plot` with the same parameters shows the pages first.
* Many objects of a drawing at once: `select` (`box`, `like`, `block`, `layers`) gives their handles, the sum of their
  lengths and areas; `edit` with `targets` changes them in one step.
* Drafting: `trim`, `extend`, `fillet`, `chamfer`, `offset`, `join`, `stretch`; `preview` with the same request shows the
  shapes that would go and come. A dimension of what is there: `add` a `DIMENSION` with `of`.
* Words in a drawing: `find_text`, then `replace_text` (`only` for some of the places). How many doors: `blocks`, `count`.
* Circles and arcs that a drawing holds as chains of short lines: `line_circles` lists them, `edit` `make_circles`
  (`all: true`, `block: NAME`, or `handles` with one line of each) puts real circles and arcs in their place.
* A plan that came as a PDF: `pdf_pages {file}` tells what is on its pages and at which scale, `new_dxf {pdf: {file, page,
  scale}}` makes a drawing of one, with real lines and texts. Check one dimension that is written on it.
* A plan that somebody else drew: `find_walls` proposes its walls, doors, windows and rooms with their areas. Show them to the
  person before you put them into a house sketch with `sketch_add`; what has `sure: false` needs a look.
* A plan of a storey on paper from any model: `plan_sheet {storey?, scale?, lang?}` gives it as DXF.
* The same as sheets with frames, title blocks, numbers and general data: `sheet_set {stamp: {code, object, organisation, people}}`;
  after a change of the model `sheet_set {old: [...]}` brings them up to date and keeps what a person has written into them. Never
  invent a name, a date or a code for a title block: ask, or leave it out. `sheets_pdf` makes one PDF of them.
* The bars of a slab, a wall, a column, a beam, a footing or a stair: `rebar_rule {guid}` tells how they lie or would lie, `edit` `lay_rebar {rule}`
  with `dry_run` first tells what will come of it (`stuck`: bars without a free place; `into`: neighbours that they go into), then the same without it.
  The strength is not reckoned: an engineer confirms diameters and steps, say so. The bars of a house of SIKKATU stay as they are calculated.
* `rebar_check` finds bars that are in one another's way or out of the concrete, with `norm: "sp63"` by the Russian code too; `rebar_schedule`
  has the positions, how to cut the bars and what to buy.
* Which rooms there are and how one goes through them: `rooms {storey?}`. How long the sun shines into a window: `sun {date, lat, lon}`.
* The working drawings of the reinforcement of a model with bars: `sheet_set {what: ["general", "schemes", "formwork", "steel", "bars"]}`. `bars` of the
  reply says whether every bar of the model is on a drawing. A house of SIKKATU has its bars drawn by SIKKATU: give those sheets as
  `ready: [...]`, they are numbered and put into the set. Do its sheets lie with the model (`sheet_set {about: true}` has them in `beside`), give
  `ready: "beside"`: the storeys whose plan is there are not drawn again. Read `outdated` of each sheet and say which ones are older than the
  model, and of what. `sheet_links {drawings, guid}` tells on which sheets an element is.
* How much formwork and how much concrete to order: `formwork {storey?}`. Its `concrete` counts a place that a beam and a slab share
  once; the volumes of `takeoff` are those of the elements as they are drawn, and their sum is more than is poured.
* What is poured on one day, in which order and how many cubic metres to order: `pours {waste: 5}`. When one pour is too much for a day, set a
  joint in its slab: `edit` `add_joint {at: [x, y]}` with `dry_run` first, and tell the person where it went and why. The place of a joint is
  agreed with the designer; say so.
* A steel plate or anchor bolts in the concrete: `edit` `add_embed {at: [x, y, z], face: [x, y, z]}` on the slab, the column, the wall, with
  `dry_run` and `check: ["rebar_check"]` first. `embed` tells where it went, by how much it was moved and how deep the anchors go; `clear:
  false` means that it runs into bars that cannot step aside, then another place is better. The strength of a part is not reckoned: say so.
* How an element is tied and what is looked at before concreting: `site`, then `site {guid, lang}`; read the steps out one at a time, with the counts
  of `take`. What the person finds goes into `site_answer {guid, check, answer}`: only what they have seen themselves, never `ok` by yourself.
  With a `danger` begin with it. The report is `site_report {guids, file}`; names, dates and signatures in it stay empty, they are not yours to fill.

* Where a mistake of the builders costs most: `results {mode: "mistakes", lang}` and `design.mistakes` of `results {lang}`, the most delicate part
  first. `carries` is how many times all the loads the part still carries after it; under one it falls. The numbers are of SIKKATU, say so.
* A run between two fixtures: `add_run` with `from` (or `from_element`) and `to` and no `path` finds its own way round
  columns, beams, stairs and other runs; `find_route` shows up to three ways first. `no_route` names what stands in it.
* How much sun the windows get on a day: `sun {date}`; without a place in the model give `lat` and `lon`.
* Pipes and ducts against the structure, also between two files: `{"op":"clash","session":N,"with":{"file":"structure.ifc"}}`.
  Work through `groups`, not `findings`: one group is one straight run, `moves` are the shifts that free it of everything
  around, the shortest first; `stopped_by` says what stops the others. A finding with a closed `note` was accepted by a person.
* What a client requires of a model comes as a file `.ids`: `{"op":"ids_check","ids":"NAME.ids"}`. `fix` of a group is the
  edit that meets the requirement: add `value` (one of `values`; when there are none, ask the person or take it from the
  drawings, do not invent it) and send all `items` in one `edit_batch`.
* The loads of a house that SIKKATU made lie beside its model as `NAME.loads.json`: `{"op":"loads","file":"house-1/model.ifc"}`
  tells the weight, the load cases, the columns and the piles; `"of": GUID` what one part carries and where it goes. For a
  picture add `"loads"` to `view`, for the screen of the person to `show`: `"way"`, `{"mode":"bear","kind":"pile"}`,
  `{"mode":"loads","storey":"Level 2","combination":"cmb-8"}`. When `model` is not `same`, say that the loads are of
  another version of the model.
* The results of its calculation lie there as `NAME.results.json`: `{"op":"results","file":"house-1/model.ifc"}` tells what is nearest
  to its limit, `"of": GUID` the forces of one part. Its `summary` has ready sentences on what the calculation shows: begin with them. When it is refused with `results_left_out`, tell the reason in `msg`: the house has changed since, or the calculation cannot be trusted. Pictures as with the loads: `"results"` in `view` and `show`: `"used"`, `"shape"`,
  `{"mode":"bars","what":"moment","kind":"beam","storey":"Level 2"}`, `"slabs"`. **Always pass on its `notes`**: they say what has not been
  checked. Never call a house safe because nothing is over its limit: `unchecked` parts have not been compared with one.

## 3. Before and after an edit

* Find the targets first: `find` with a selector (`IfcWall`, `IfcDoor`, ...), then `get` with the GlobalId.
* Try a change without making it: `"dry_run": true` on `edit` or `edit_batch` answers in full and changes nothing;
  `"check": ["mep_check", "model_check"]` adds the findings the change would add.
* A refusal has `reason`, `param`, `details` and up to three `fix` requests that work: read `reason`, not the words,
  and prefer a `fix` to a guess.
* Give every edit a `request_id` and repeat the same request with it after a lost connection: it is not done twice.
* An edit that would leave no element or no storey is refused (`model_wipe`); start again with `new_ifc` instead.
* After the edits: `validate` (structure), `mep_check` (joints, slopes of drains,
  hot and cold water, bends, fixtures without water or drain; `fix` of an open end puts a tee), `model_check` (walls, openings, overlaps, runs
  through walls without an opening, openings for runs near doors and ends, layers, rooms without a slab, an
  entrance, runs through beams and columns, rooms that cannot be reached, blocked doors), then
  `{"op":"save","session":N,"file":"NAME.edited.ifc","passport":true}`. When a `NAME.edited.ifc` is there already and
  is not yours, it holds the person's own edits: take the next free name, `NAME.edited-2.ifc`.

## 4. The answer to the person

Say:

* the status: done, partly done or not done;
* the file written;
* the GlobalIds of what was made and changed;
* which checks ran, what they found and what is left open;
* the `sha256` of the saved file from the passport;
* what could not be done, and why (the `reason` and `msg` of the refusal).
