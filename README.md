# SikkatuCAD

[Русский](README.ru.md) | [中文](README.zh.md) | [Español](README.es.md) | [ไทย](README.th.md)

![SikkatuCAD](docs/readme-image.jpg)

**A house in your hands: its drawings, its 3D model and its calculation, on a tablet or a phone.** SikkatuCAD opens, draws and edits **DXF**, **DWG** and **IFC** files. It is free and open source, without ads, without an account and without the internet.

Interface: English / Русский / 中文 / Español (México) / ไทย. A local API lets an AI agent on the same device edit the file that you have open.

**[Download the app (APK)](https://github.com/sikkatu/SikkatuCAD/releases/latest)** · **[Beginner's guide (PDF)](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-en.pdf)** · [Telegram chat](https://t.me/sikkatuCAD) · [Sample files](https://github.com/sikkatu/samples_dxf_dwg_ifc)

<img src="docs/media/en/hero.avif" width="100%" alt="The app on a tablet: a house is cut open with a finger, then a walk through it, its loads, the results of its calculation, the bars in its concrete, two versions compared, a bill of quantities, a clash, a drawing that is trimmed and a duct that is laid">

## See it at work

These are the real screens of the app, all filmed on one house.

<p align="center">
<img src="docs/media/en/walk.avif" width="410" alt="A walk through the house. Walk up to the house, as on the street. In through the door, from room to room. Up the stairs to the next storey.">
<img src="docs/media/en/rebar.avif" width="410" alt="Reinforcement. See the bars through the concrete. Touch a bar: size, shape, length, weight. Change the step, and it is laid anew.">
<img src="docs/media/en/sheets.avif" width="410" alt="Working drawings. A set of drawings from the model. Slabs, beams, columns: with frame and stamp.">
<img src="docs/media/en/site.avif" width="410" alt="Reinforcement on the site. What to tie first and what next. And what to check before concreting.">
<img src="docs/media/en/loads.avif" width="410" alt="Loads of a house. The house weighs 511.8 t: who carries how much. What lies where: floors, walls, people, a tank. Touch it: what this number is made of. Where every tonne goes, down to the piles.">
<img src="docs/media/en/analysis.avif" width="410" alt="Analysis and force diagrams. How much of the limit is used. How the house will settle and bend. Force diagrams of beams and columns. Maps of moments in the slabs.">
<img src="docs/media/en/section.avif" width="410" alt="Sections and colours. Cut it by height: just slide a finger. A cut in any direction. Colours by storey and by material.">
<img src="docs/media/en/compare.avif" width="410" alt="Comparing versions. Two versions of a model in one picture. What has moved, where to and how far. The same with DWG and DXF drawings.">
<img src="docs/media/en/takeoff.avif" width="410" alt="Bill of quantities. Everything is counted, waste included. Touch a line: these are its elements. As a table: ODS, XLSX or CSV.">
<img src="docs/media/en/checks.avif" width="410" alt="Checking the model. A duct through a beam? It finds it. It says where to move it, and moves it. Checks the client's requirements (IDS).">
<img src="docs/media/en/edit.avif" width="410" alt="Editing in 3D. Ready elements stand where you point. A duct gets its bends by itself.">
<img src="docs/media/en/draw.avif" width="410" alt="Drawing with a finger. One slide trims all that is too long. Pull a dimension out with a finger. A circle made of lines is a circle again.">
<img src="docs/media/en/paper.avif" width="410" alt="Notes and paper. A note right on the drawing. With words, a photo and your voice. On paper at an exact scale.">
<img src="docs/media/en/sketch.avif" width="410" alt="Your house with SIKKATU. Draw the plan with a finger. SIKKATU sends variants: choose one. And the finished house comes back in 3D.">
</p>

## What SikkatuCAD does

- **A walk through the house before it is built.** In through the front door, from room to room, up the stairs. Walls stop you, doors open, and where the head would not pass the height is told.
- **The reinforcement, seen through the concrete.** Every bar with its position, shape and weight. Change the diameter or the step, and the bars are laid anew; the check finds those that are in one another's way. The strength stays the engineer's.
- **Working drawings with one button.** Slabs, beams, columns, stairs and details with sections, schedules, a frame and a title block, as a PDF or DXF.
- **Rebar on site, step by step.** What to tie first and what next, what to look at before the concrete comes, and a report with photos. All of it without a network.
- **The loads and the calculation of a house, on its model.** Who carries how much, the way of every tonne down to the piles, the sag, force diagrams, maps of the moments in the slabs. A tap tells what a number is made of.
- **A cut in any direction:** by height, or along a wall, a floor or a roof. Colours by storey, by material or by any number in the file.
- **Two versions in one picture.** Green was added, red was removed, amber was changed, in a model and in a drawing.
- **A bill of quantities with the waste.** It is saved with its formulas as `.ods`, `.xlsx` or `.csv`.
- **Clashes are found and put right.** A duct goes through a beam: you see where and how deep, and one button moves it out of the way. The requirements of the client (IDS) are checked too.
- **It edits, and does not only show.** In DWG and DXF: trimming, dimensions, blocks, layers. In IFC: walls, doors, pipes and ducts with their bends.
- **A PDF becomes a drawing, and a drawing a PDF at an exact scale. Notes with photos and voice.** At 1:50 a metre is 20 mm on the page.
- **Everything stays on your device.** The app does not go online, asks for no account and shows no ads. All of its source code is here.

## Beginner's guide

[56 pages of pictures](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-en.pdf): what to press, and what comes of it.

<a href="https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-en.pdf"><img src="docs/media/en/guide.avif" width="100%" alt="Pages of the beginner's guide"></a>

[English](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-en.pdf) · [Русский](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-ru.pdf) · [中文](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-zh.pdf) · [Español](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-es.pdf) · [ไทย](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-th.pdf)

## All its features

### Drawings (DXF / DWG)

<details>
<summary>The whole list</summary>

- **Open and view** construction drawings (facades, plans, sections), 2D and 3D;
- **Select** an object by tap and see its properties (layer, colour, linetype, lineweight, geometry, and length,
  perimeter or area); any object, text, block, dimension and hatch included, is outlined;
- **Edit**: move (the object stays as a ghost where it goes, the shift is shown live and can be typed), rotate, scale, copy (also as a row of copies), mirror, explode, delete;
  change layer, colour, linetype and lineweight; edit text; edit coordinates, radius, angles and polyline vertices;
- **Trim, extend, round or cut a corner, parallel line, stretch, mirror**: while the finger is on the sheet, red shows what
  will go and green what will come; lifting the finger does it. One slide across many lines trims or extends all of them; a
  magnifier shows the place that the finger covers;
- **Many objects at once**: choose them with a frame, by taps, or all similar ones, then move, turn, copy, join, delete them
  or change their layer and colour in one step;
- **Dimension of an object**: touch a line, an arc or a circle and pull the dimension out of it: length, radius, diameter,
  arc length, the angle or the distance between two lines;
- **Find and replace text** in labels, attributes, tables and blocks; **count blocks**, with those that lie exactly on one
  another, as a table;
- **Circles and arcs made of lines**: some programs save every curve as a chain of short lines; a tap chooses the whole
  circle or arc with its size and centre, and one button turns it, or all of them, into real ones, inside blocks too;
- **Draw** (live: the shape is previewed under your finger before it is added): line, polyline, rectangle,
  polygon, circle (also by 2 or 3 points), arc (also by 3 points), ellipse, text, multiline text, point, dimension,
  leader with a note; exact coordinates and sizes are typed in the **Numbers** panel;
- **Smart pen**: a freehand stroke turns into a line, circle, rectangle or polyline;
- **Blocks**: insert a block, or make one from the selected object;
- **Start a new drawing** — it is a real `.dxf` file in `Drawings/` (shows up in Files → Recent, auto-saved as you draw);
  "My drawings as ZIP" saves everything you made in the app as one archive: Android deletes these files together with the app;
- **House sketch for Sikkatu**: a new drawing can be a sketch of your house: the plot, rooms with their names, doors,
  windows, the stair, the entrance and north, storey by storey on the agreed layers; the areas and the sides are written on the screen;
  a room moves, turns and is copied with its name, doors and windows, a storey is copied onto the next one;
  "Check sketch" says what Sikkatu would not read, and "Send to Sikkatu" checks it first and puts it into the project folder as `sketch.dxf`, or hands it to any app with "Share…"; rooms of 15 kinds, the dining room and the stair among them;
- **Underlay**: a photo, a scan or a page of a PDF lies under the drawing, one for each storey of a sketch; a line along a
  size you know puts it to scale and straightens it, and you draw the plan over it; the picture stays in the app and is not written into the drawing;
- **A PDF as a drawing**: a plan that a program has printed as a PDF opens with real lines, arcs, fills and texts, on its layers,
  to measure and to edit; the scale is read from the page, typed, or taken from one length that you know;
- **Find walls and rooms** on a plan that somebody else drew, or that came as a PDF: walls, doors, windows and rooms with their
  areas lie over it, a touch leaves one out, and one button makes a house sketch of the rest;
- **Answer to Sikkatu**: on a sheet with variants of a plan you give stars, choose the one to build and write remarks at places
  of the plan; the answer goes back beside the sheet, or to any app;
- **Layers**: create, show / hide, freeze, change colour, delete an empty layer; the layer for new objects is chosen in the draw panel;
- **Hatches** (fill and pattern lines), **tables** and dimensions with arrows and numbers are drawn;
- **Line weights**: lines are drawn with the weight the file gives them (the View panel switches it);
- **Translate text labels** (TEXT / MTEXT / ATTRIB) between **any languages** (add any target languages in the panel):
  export texts to JSON → translate → import back into the drawing;
- **Measurements**: distance, angle, area, with snapping to end points, midpoints, centres, nodes, intersections and the
  nearest point (the kind is named on the screen); a finger aims, a small window beside it shows the numbers live,
  lifting the finger puts the point down; the overall size of the drawing; PNG view export;
- **Text in any script**: the text of drawings and models is shaped for every script the device has fonts for (Thai
  and the scripts of Europe, the Caucasus and the Middle East are built in);
- **Text where the file puts it**: centred and right-aligned text, multiline text by its attachment point and its
  width, as high as the file says at any zoom (a label too small to read is a thin frame);
- **Paper sheets**: "Model / sheets" shows a layout of the drawing as AutoCAD does: its frame and title block, and the
  model through each viewport at its scale, cut at the viewport (layers frozen there are left out); measure on the
  sheet in paper units, pick an object and show it in the model;
- **PDF and print at an exact scale**: a frame of paper lies on the drawing and a finger moves it; at 1:50 a metre is 20 mm on
  the page, and the ruler of 100 mm at its foot shows whether the printer kept the scale; A0 to A5, Letter to ARCH E, a large
  drawing also over many pages with marks for gluing; the paper sheets of the drawing one by one or all in one file; in
  colour, black or grey; the text can be searched, the layers switched off, and a reader of PDF that measures knows the scale;
- **Notes on a drawing**: at a point, a cloud, an arrow or a freehand line you write what is wrong, with photos (you can draw
  on them), your voice, who is to do it and by which day; answers, "done" and a list of all notes; they lie beside the
  drawing, which is not changed, and go out as a PDF with a picture of every place or as BCF 2.1 or 3.0;
- **Undo / redo** with two buttons over the sheet, and **save** as DXF or DWG.
- **Icons and tooltips**: every button has an icon (no ellipses in labels) and a tooltip on the long press;
  the full README is readable in the app (EN / RU / ZH / ES / TH).

</details>

### IFC models

<details>
<summary>The whole list</summary>

- **Open and view in 3D** (OpenGL ES 3.0): orbit, pan and zoom, fit view ("All"), section by height (walls show their layers in the colours of their materials), tap an element to see its properties; "Details" gives its numbers (length, area, volume, layers of a wall; area and volume of a room; the length of a run); a touch beside a thin column takes it, and a list with a search finds any element by name, mark, storey or kind;
- **Walk through the house** before it is built: from the front door through the rooms and up the stairs, with your eyes 1.6 m over the floor. Doors open, walls stop you, and where the head would not pass the height is told; storeys and rooms are reached from a list as well;
- **See what matters**: hide a storey, a kind of elements or one element, or leave only it; colour the model by storey, material, type, a measured size or any property of the file; numbers get a scale with a legend, a limit of your own and the numbers on the elements (how much of its strength each beam uses, when a calculation wrote it into the file), a tap on a step leaves only its elements, and the coloured elements are saved as a table; an upright or slanted cut parallel to a wall, a floor or a roof that you tap, together with the section by height;
- **New 3D model** from scratch, with storeys: it is a file in `Drawings/` and is saved after every change;
- **Translate texts**: the names, descriptions and text properties of the elements go to a translation file and back (the same flow as for drawings), and a copy of the model is saved per language; **Settings** are in the bar of this screen too;
- **Edit**: change attributes and properties right in the property panel (with the standard property sets and quantities of IFC2X3, IFC4 and IFC4X3 and their allowed values), move, rotate, copy, delete, choose another type or another storey from a list;
- **Move, copy and turn with a ghost**: a translucent ghost shows where the element goes, and a card shows the numbers live and takes them typed; one finger carries the ghost along the floor or up and down its Z axis, which is drawn on the screen; nothing is written before "Apply";
- **Walls**: walls join at their ends and sides with mitred corners; a wall is drawn on its middle line or on a face and is made of layers of materials in millimetres (ready wall types or your own); a wall can be split; walls joined to a moved wall follow it; walls of other programs (Sikkatu, ArchiCAD ...) can be taken over and then join and follow as your own;
- **Rooms, slabs and stairs**: rooms found from the walls, with number, name, area, perimeter and volume; slab, floor and ceiling by a room; copy of a storey; straight, L and U stairs by the norms of Thailand or Russia, with the opening in the slab above;
- **Doors, windows and openings**: slide along the wall, change the size of an opening and the way a door opens, shift a wall across its axis together with its openings and fillings;
- **Add**: storeys, walls, slabs, columns, beams, openings, doors, windows and elements of any IFC4 class; a **palette of ready elements** with pictures (equipment, pipes, ducts, sanitary, electric, furniture, wall types) and a palette of your own from a file; units hang on walls or under ceilings and move with them;
- **Pipes, ducts and cable trays**: runs laid with taps, turning only by the bends the system really has, from the "+" at a free port or from a tee put into a pipe; "Find the way" leads a run round columns, beams and stairs to the fixture that you touch; systems, "Show network" and "Check networks", which also knows the slope of drains, hot and cold water, and fixtures without water or drain;
- **Openings and sleeves for runs**: openings are cut where runs pass walls and slabs and follow the run when it moves; sleeves for water, sewage and refrigerant lines; the table of openings (CSV); **wall sheets for the factory** (DXF) with the openings, sleeves, marks and dimensions;
- **Bill of quantities**: walls, slabs, roof, windows, doors, frame, reinforcement by class and diameter, pipes and ducts of the model or of one storey by type, material and size: pieces, metres, m² and m³, and what to buy with a waste allowance; a tap lights the elements up; saved as a table with formulas in the open format OpenDocument (`.ods`), as `.xlsx` or `.csv`;
- **Laying the reinforcement** in the slabs, walls, columns, beams, footings and stairs (straight or with landings) of any model by the diameters and steps that you give, with extra bars over the columns that a slab hangs on; bars go round the openings and are laid again when the concrete changes; the outcome can be checked by SP 63. The app does not reckon the strength: an engineer confirms the numbers;
- **Sheets with a frame and a title block** from any model, as one PDF and as DXF drawings: the general data with the list of the sheets, the plan of each storey (cut walls, axes, three rows of dimensions, marks of doors and windows, areas of rooms, the table of the openings), the schedules of the reinforcement. **Working drawings of the reinforcement** with one button: layout schemes with marks, every column, beam, wall, slab and stair with its bars, sections, steps and dimensions, specifications, steel by marks, formwork drawings with the area of the boards and the concrete to order, pours with construction joints where the code allows them and bars lapped there, embedded plates and anchor bolts with a drawing for the workshop, details of the joints between elements; equal elements are one drawing, and every bar of the model is on it. Ready sheets of SIKKATU and of other programs go into the same set and get their numbers; those that lie beside the model are found by the program, and each says what the model has otherwise. The numbers of sheets are links, on the screen and in the PDF; a touch of a wall or a window on a sheet shows it in 3D, and an element of the model its place on the sheets. The title block is that of ГОСТ Р 21.101-2026 or your own. When the model changes, a sheet says that it is out of date and is brought up to date with what you have written on it; **hours of sun** in each window on a day, with the shade of the house itself;
- **Rebar on site**, without a network: every element with bars in the order that the house is built, tied step by step: which bars come first, how many of which position, a picture of each step on the model. Before the concrete comes five to eight things are looked at with the numbers of the model and how far a bar may be from its place; an answer is a note with photos and your voice, and a change of the model makes it an old one. Where the calculation of SIKKATU says what a mistake costs, that place comes first. The report is a PDF with pictures and photos; names, dates and signatures stay empty for those who sign;
- **Compare versions**: two releases of a model (.ifc) or of a drawing (.dwg, .dxf) in one picture: added green, removed red, changed amber where it was and where it is. One edit is one entry: a moved wall with its door, the walls that end at it and the new areas of the rooms; a tap goes to the place. "This file as it is saved" shows what you have not saved yet; the list is saved as a table (`.ods` or `.xlsx`);
- **Clashes**: pipes, ducts and cable trays that run into beams, columns, walls and each other, also between two files (structure and services). One straight run is one entry: how deep it goes in, where in the beam, and how far to lower, raise or shift it to be free of everything around, with a button that does it; "Meant to be so" keeps an accepted one out of the list for good; saved as a table or as notes (BCF);
- **Requirements (IDS)**: the model against a file of requirements of the client (`.ids`, the open standard of buildingSMART) or against the built-in "Basic check of a house": what is missing and where, and the missing value filled in for all elements at once; saved as a table or as notes (BCF);
- **Loads of a house**: SIKKATU writes them beside its model (`model.loads.json`), and the button "Loads" shows them over it: who carries how much, what lies where, and the way of every tonne down to the piles; by load cases, combination and storey; a touch tells what a number is made of and by which document; saved as a table;
- **Results of its calculation**: SIKKATU writes them beside the same model (`model.results.json`), and the button "Analysis" shows them: how much of its limit each part has used, how the house goes down and bends, the diagrams of forces along beams and columns, the maps of moments in slabs; at worst or by combination and storey; what the calculation has not checked is said next to it; saved as a table; "Mistakes of the builders" colours the house by what a forgotten bar, stirrups set too far apart, trodden upper bars or a weaker concrete would leave of each part, the most delicate place first.
- **Check model**: crossing walls, short gaps, overlaps, runs without openings, the headroom of stairs, rooms that cannot be reached, a door blocked by furniture; a tap on a finding lights its elements up;
- **Notes** (BCF 2.1 or 3.0) on an element, with a picture of the view, photos and your voice, which other BIM programs read; numbered pins on the elements of open notes, a tap opens the note;
- **Highlight and isolate**: elements that another program asked to show are painted and the rest dimmed, or only they are kept; the button "Whole" returns the whole model;
- **Measure in space**: distance (with the shift in X, Y and Z, the length in plan and the slope), angle and area; a finger aims at the model, a small window beside it shows the numbers, lifting the finger puts the point down;
- **Tools at hand**: the tools of Edit can stand as a strip of icons on the right;
- **Undo / redo** and **save** as IFC.

</details>

### Exchange with other programs

<details>
<summary>The whole list</summary>

- **Inbox** (Settings; a small button with a number appears in the header while something is new): the folders that
  programs and agents leave in the exchange directory of the app, newest first, marked *new*, *updated* or *asked to show*;
  a file opens where it lies, not as a copy; the app removes a folder 30 days after its newest file, unless you saved edits
  in it, and loose files after a day;
- **Save** a file of a folder: the result is written next to it as `NAME.edited.EXT` with an **edit passport**
  `NAME.edited.json` (what was changed, step by step; the journal continues when you open the saved file again); edits of
  another day stay beside it (`NAME.edited-2.EXT`);
  the source is not touched;
- **File changed by another program while it is open** (a drawing or an IFC model): without your edits it is read
  again quietly; with edits the app asks "Open new version" or "Keep mine";
- **Show in model**: from a drawing element with a GlobalId to the same element in the IFC model of the same folder;
- a program can ask the app to show an element: the app opens the file and selects it; it can also highlight or
  isolate elements by their GlobalId, in an IFC model and on a drawing sheet ("Show all" returns everything).

</details>

### For AI agents

<details>
<summary>The whole list</summary>

- **Optional API for AI agents** (off by default): an agent in Termux or PRoot, a script or `adb` can read, search, measure, render and **edit**
  IFC models and drawings, both files and the document you have open in the app. The API is JSON over the `cadtool` command line,
  an Intent or HTTP on `127.0.0.1`, with a token. There is no built-in MCP server: the API is plain JSON and
  is described in [docs/API.md](docs/API.md).
- The same API covers exchange folders (`FOLDER/NAME`) with file hashes, the edit passport, `show` (open, select,
  highlight, isolate) and operations that find and snap to points of a drawing (`pick_at`, `snap_at`, `measure_points`);
  a model in short for an agent (`summary`), `model_check`, and a whole model built in one request.

```bash
cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}'
cadtool call plan.dxf '{"op":"bbox"}'
```

</details>

## Sample files

Real building models (IFC) and drawings (DWG, DXF) to try the app with are in the repository [samples_dxf_dwg_ifc](https://github.com/sikkatu/samples_dxf_dwg_ifc): a duplex house and a clinic with architecture, structure and building services, the FZK house, drawings with dozens of entity types. Only files that their publishers allow to be passed on are there, each folder with its source and license. Download a file and open it in the app.

## Missing a feature?

If you see a paid option in a closed-source competitor, tell us: we will build it as open source and keep it free. Open an [issue](https://github.com/sikkatu/SikkatuCAD/issues) or write in the [Telegram chat](https://t.me/sikkatuCAD).

## Privacy

The app **does not send anything to the internet**. All drawing operations run locally on the device.
You can verify this yourself — the full source code is in this repository.

The app declares the `INTERNET` permission for one reason: the optional **API for agents** (off by default,
see [docs/API.md](docs/API.md)) listens on `127.0.0.1`, and Android allows even that only with this permission.
The app makes no outgoing connection, and the server cannot be reached from the network.

The microphone (`RECORD_AUDIO`) works only while you record a note with your voice, and the app asks for it the first time you do.

## Building

```bash
git clone https://github.com/sikkatu/SikkatuCAD.git
./gradlew assembleDebug
# APK: app/build/outputs/apk/debug/app-debug.apk
```

Requirements: JDK 17, Android SDK 34. Native DWG engine (Rust):

```bash
cd rust-bridge
cargo build --release --target aarch64-linux-android --lib
# copy libcadbridge.so to app/src/main/jniLibs/arm64-v8a/
```

## License

SikkatuCAD is free software under the [GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later).
You may use, modify and redistribute it. Modified versions that you distribute or offer over a network must be published with their source code under the same license.
The names "Sikkatu" and "SikkatuCAD" and the cone logo are trademarks and are not covered by this license (see [NOTICE.md](NOTICE.md)).
Third-party components: [NOTICE.md](NOTICE.md).
