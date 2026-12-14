# SikkatuCAD

[Русский](README.ru.md) | [中文](README.zh.md)

![SikkatuCAD](docs/readme-image.jpg)

CAD and BIM editor for Android. Opens, draws and edits **DXF**, **DWG** and **IFC** files: select an object by tap, change it, add new ones, undo, save.
It also has a local API, so an AI agent on the same device can edit the file you have open.
Interface: English / Russian / Chinese.

## Features

### Drawings (DXF / DWG)

- **Open and view** construction drawings (facades, plans, sections), 2D and 3D;
- **Select** an object by tap and see its properties (layer, colour, linetype, lineweight, geometry, and length,
  perimeter or area); any object, text, block, dimension and hatch included, is outlined;
- **Edit**: move, rotate, scale, copy (also as a row of copies), mirror, explode, delete;
  change layer, colour, linetype and lineweight; edit text; edit coordinates, radius, angles and polyline vertices;
- **Draw** (live: the shape is previewed under your finger before it is added): line, polyline, rectangle,
  polygon, circle (also by 2 or 3 points), arc (also by 3 points), ellipse, text, multiline text, point, dimension,
  leader with a note; exact coordinates and sizes are typed in the **Numbers** panel;
- **Smart pen**: a freehand stroke turns into a line, circle, rectangle or polyline;
- **Blocks**: insert a block, or make one from the selected object;
- **Start a new drawing** — it is a real `.dxf` file in `Drawings/` (shows up in Files → Recent, auto-saved as you draw);
- **Layers**: create, show / hide, freeze, change colour, delete an empty layer; the layer for new objects is chosen in the draw panel;
- **Hatches** (fill and pattern lines), **tables** and dimensions with arrows and numbers are drawn;
- **Line weights**: lines are drawn with the weight the file gives them (the View panel switches it);
- **Translate text labels** (TEXT / MTEXT / ATTRIB) between **any languages** (add any target languages in the panel):
  export texts to JSON → translate → import back into the drawing;
- **Measurements**: distance, angle, area, with snapping to end points, midpoints, centres, nodes, intersections and the
  nearest point (the kind is named on the screen); auto-dimensioning; PNG view export;
- **Undo / redo** and **save** as DXF (reliable) or DWG (experimental).
- **Icons and tooltips**: every button has an icon (no ellipses in labels) and a tooltip on the long press;
  the full README is readable in the app (EN / RU / ZH).

### IFC models

- **Open and view in 3D** (OpenGL ES 3.0): orbit, pan and zoom, fit view ("All"), section by height, tap an element to see its properties;
- **Translate texts**: the names, descriptions and text properties of the elements go to a translation file and back (the same flow as for drawings), and a copy of the model is saved per language; **Settings** are in the bar of this screen too;
- **Edit**: change attributes and properties, move, rotate, copy, delete, change the type (for example IfcWall → IfcWallStandardCase), assign to a storey;
- **Doors, windows and openings**: slide along the wall, change the size of an opening, shift a wall across its axis together with its openings and fillings;
- **Add**: storeys, walls, slabs, columns, beams, openings, doors and windows;
- **Highlight and isolate**: elements that another program asked to show are painted and the rest dimmed, or only they are kept; the button "Whole" returns the whole model;
- **Measure in space**: distance (with the shift in X, Y and Z, the length in plan and the slope), angle and area; a finger aims at the model, a small window beside it shows the numbers, lifting the finger puts the point down;
- **Undo / redo** and **save** as IFC.

### Exchange with other programs

- **Inbox** (Settings; a small button with a number appears in the header while something is new): the folders that
  programs and agents leave in the exchange directory of the app, newest first, marked *new*, *updated* or *asked to show*;
  a file opens where it lies, not as a copy; the app removes a folder 30 days after its newest file, loose files after a day;
- **Save** a file of a folder: the result is written next to it as `NAME.edited.EXT` with an **edit passport**
  `NAME.edited.json` (what was changed, step by step; the journal continues when you open the saved file again);
  the source is not touched;
- **File changed by another program while it is open**: without your edits it is read again quietly;
  with edits a bar asks "Open new version" or "Keep mine";
- **Show in model**: from a drawing element with a GlobalId to the same element in the IFC model of the same folder;
- a program can ask the app to show an element: the app opens the file and selects it.

### For AI agents

- **Optional API for AI agents** (off by default): an agent in Termux or PRoot, a script or `adb` can read, search, measure, render and **edit**
  IFC models and drawings, both files and the document you have open in the app. The API is JSON over the `cadtool` command line,
  an Intent or HTTP on `127.0.0.1`, with a token. There is no built-in MCP server: the API is plain JSON and
  is described in [docs/API.md](docs/API.md).
- The same API covers exchange folders (`FOLDER/NAME`) with file hashes, the edit passport, `show` (open, select,
  highlight, isolate) and operations that find and snap to points of a drawing (`pick_at`, `snap_at`, `measure_points`).

```bash
cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}'
cadtool call plan.dxf '{"op":"bbox"}'
```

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
