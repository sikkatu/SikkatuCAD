# Changelog

Everything listed under a version is new since the version below it. The short texts that F-Droid shows live in
`fastlane/metadata/android/<locale>/changelogs/<versionCode>.txt`; this file is the full list.

## Unreleased

### Houses from SIKKATU (new)

- **What a mistake on the site costs**, for every part of the house: "Analysis" → "Mistakes of the builders" colours
  the house by how many times the loads a part still carries if a bar is forgotten, the stirrups stand too far apart, the upper
  bars are trodden down or the concrete is weaker, and lists the most delicate places first. "Rebar on site" says it beside the
  check that finds the mistake, before the concrete comes.
- **The lengths that bars are sold in and the classes of the steel** are taken from the calculation beside the model, so the
  schedule cuts and the check judges with the numbers of this house. Lengths that you have typed yourself stay.
- A model that came without its stirrups, or without its bars, says so and why.
- Parapets and floors on the ground are called by their names.
- **The sheets of the house that SIKKATU has drawn** (plans, roof, sides, sections, windows and doors, the plot) are found beside the model and make the set.
  A storey whose plan is among them is not drawn a second time, and the general data have the words of their title blocks.
- **A sheet says when it is older than the model**: which walls and windows stand otherwise, what is gone and what is new. A sheet of another
  house is told apart. When newer sheets lie beside the model, one touch takes them.
- **A ZIP of a house stays together**: the model with its loads, its results and its sheets. The loads and the results of a model that is opened from
  the files of the app are found too.
- Windows and doors have the marks of the model (`Tag`) on our plans and in the bill of quantities, so they are the same on every drawing.

### Sheets

- **The numbers of the sheets are links**, on the screen and in the PDF: the list of the sheets, the marks of cuts and details, "on sheet 7" in words.
- **From a sheet to the model and back**: touch a wall or a window on a sheet to learn what it is and to see it in 3D; an element of the model
  has "On the drawings", which opens its sheet with a line round it.
- For programs: `sheet_links`, `sheet_at`, `sheets_pdf {map}`, `sheet_set {ready: "beside", own_plans}`.

### Fixed

- A sentence that names a ready sheet ("on sheet A-30") has the number that this sheet got in the set.
- The number of a sheet beside the mark of a cut stood apart from it after ready sheets were numbered.
- Areas that end in half of the last digit are rounded up: 7.935 m² is 7.94 and no longer 7.93.
- The notes on the bars stood in the general data of the architect's set as well.
- The marks of a model stay as they are in the file. Beams and columns whose bars lay a few millimetres differently got a mark of our
  own beside the one on their drawings. Where one mark really has different bars, the second kind is `C1a`, and the program says so.
- Level stirrups in the middle of a pile cap were taken for bars round its edges on some of the caps of a house.
- Small stirrups were left out of the file for a bending machine (BVBS).
- Laps of bars are judged by the class of the concrete also where it stands in the description of the material and not in its
  name.

## 1.6.0

A walk through the house, its reinforcement from the first bar to the working drawings and the site, drawings out of PDF pages, and
Thai.

<p align="center">
<img src="docs/media/en/walk.avif" width="410" alt="A walk through the house">
<img src="docs/media/en/rebar.avif" width="410" alt="Reinforcement seen through the concrete, and laid anew">
<img src="docs/media/en/sheets.avif" width="410" alt="Working drawings from the model">
<img src="docs/media/en/site.avif" width="410" alt="Reinforcement on the site, step by step">
</p>

### In short

- **Walk through the house** at eye level, from the front door up to the next storey.
- **Reinforcement**: see the bars through the concrete, lay them by diameter and step, check them, get their schedule and how to cut them.
- **Working drawings** of a model with one button: a frame, a title block, sections and specifications, as PDF or DXF.
- **Rebar on site** step by step, what to look at before the concrete comes, and the report. Without a network.
- **Formwork, pours of concrete, construction joints, embedded parts.**
- **A page of a PDF becomes a drawing**, and walls and rooms are found on a plan that somebody else drew.
- **"Find element"**, a touch beside a thin column, pipes that find their way, hours of sun in each window.
- **Thai**, and the beginner's guide: 56 pages in five languages.

### A page of a PDF becomes a drawing (new)

- **A plan that a program has printed as a PDF opens as a drawing** with real lines, arcs, fills and texts, on the layers of the
  PDF, to measure and to edit. The scale is read from the page, typed, or taken from one length that you know. A page that is
  only a picture still goes under a sketch.

### Walls and rooms of a plan that somebody else drew (new)

- **"Find walls and rooms"** shows the walls, doors, windows and rooms of a plan over it, with the areas. A touch leaves one
  out, a touch on a line takes the walls from its layer, and one button makes a house sketch of what is left.

### Drawings

- **Bodies (3DSOLID)**: cylinders, cones, spheres, tori and curved faces are drawn as they are. Before, only flat bodies were right.
- **What a drawing refers to is seen**: masks (WIPEOUT) hide what lies under them, lines without an end (XLINE, RAY), pictures
  (IMAGE), pages of a PDF, other drawings (XREF) and tolerance frames. The files are looked for beside the drawing; what is not
  there has its frame and its name. Objects lie on one another in the order that the drawing says.

### Models

- **"Sheets with a frame"**: the drawings of a model as a set. The plan of each storey with cut walls, axes, three rows of
  dimensions, marks of doors and windows, names and areas of rooms and the table of the openings; the schedules of the
  reinforcement; and in front of them the general data with the list of the sheets. Each has a frame, a title block by ГОСТ Р
  21.101-2026 and a number, on the smallest paper and at the largest scale that have room for it. One PDF, or a DXF for each.
- **Working drawings of the reinforcement** with one button, of any model with bars: layout schemes with the marks of piles, footings,
  columns, walls, beams and slabs, the axes and the heights; every element with its bars, sections, zones of stirrups, steps,
  dimensions, cover and laps; slabs as two plans of the lower and the upper bars; a specification on each sheet, the bent bars and the
  steel by marks. Equal elements are one drawing, beams in one line are one beam. The scale and the paper are the first at which
  nothing is written over lines. The screen tells whether every bar of the model is on a drawing.
- **Formwork**: how many square metres of boards the concrete takes, without the places where elements join, in the bill of quantities
  and on drawings of their own: the plan of the foundations and of each floor with the sections of beams and columns, the openings with
  their sizes, sections with the heights, and a table of the boards and of the concrete to order. Concrete that a beam and a slab have in
  common is counted once.
- **Pours of concrete and construction joints**: the list tells what is poured at one go, in which order, and how much concrete to order
  with the spare for losses, with the formwork and the steel of each pour; "Colour by pours" shows them in the model. A joint is set with
  a touch of a slab, a beam or a wall. It goes only where SP 70.13330 lets it, and moves to the nearest such place by itself; the bars are
  lapped at it, and the drawings have it with its distances. Other programs get the pours as groups in the IFC file.
- **Embedded parts**: steel plates with anchors and anchor bolts are among the elements to add. A touch of the concrete says where; the program finds
  the nearest place with room for the anchors, chooses how long they are and moves stirrups and bars of the nets aside, none is cut.
  A part goes, turns, is copied and deleted with its concrete, is counted in the bill of quantities, and the check of the reinforcement
  finds one that is in the way of bars, not flush or too near to an edge. The drawings have a list with the place of each, a drawing of
  every kind for the workshop, and their steel in the table.
- **Details** in the set of working drawings: how columns and walls stand on their foundation, go through the floors and meet one
  another, with the bars as they lie in the model. The layout schemes send to them.
- **Ready sheets** of SIKKATU or of another program go into the set: they get their numbers in the title block, the list of the sheets
  has them, and nothing on them is drawn again. The letter in the name of the file is the section (`A-01`, `S-01`, `R-01`): each section is a
  set with its own mark, its own general data and its own numbers. A title block of another form is left as it is.
- **Insulation and facing in front of a wall** that are elements of their own go, turn, are copied and deleted with the wall, and an opening of
  the wall is one of theirs. A plan shows them and measures the house over them.
- **Steel columns, beams, rafters and plates are weighed** in the bill of quantities.
- **Rebar on site**: every element with bars in the order that the house is built. Its bars are tied step by step: what comes first, how
  many of which position, at which step, and on the model the bars of the step are bright, those that lie there already grey. Before
  concreting five to eight things are looked at with the numbers of the model and the tolerances of SP 70.13330; "Right" and "Wrong" are
  notes with photographs and a voice, and an answer is marked when the model has changed since. When the file of results of SIKKATU says what
  a mistake costs, the place comes first. The report is a PDF with pictures, answers and photographs, and a page for the certificate of
  hidden works whose names, dates and signatures are left empty. All of it works without a network.
- **The sheets notice that the model has changed**: which of them are out of date, and what stood there and stands there now.
  "Update the sheets" draws them anew, and what you wrote, moved or deleted on them stays.
- **Each sheet is checked**: words on words or outside the frame, rooms without a name, openings without a mark, references to
  sheets that are not there, empty graphs of the title block. Nothing is made up: what you leave empty is empty on paper.
- **Your own title block** from a DXF or DWG: its attributes are known by their names, in five languages, and stay attributes.
- **A sheet warns when the strength is not checked**: an element whose size, opening or concrete was changed after the calculation
  is named over the title block of each sheet that shows it. The mark is kept in the element, so the sheets of the saved model warn as well.
  Whoever has checked the element says so on its card.
- A sheet of SIKKATU says at saving that its next release draws it anew, without your change.
- **Reinforcement in the bill of quantities**: bars and meshes by class and diameter with their length and mass, and kilograms for
  a cubic metre of concrete. Bars that are parts of a slab or a wall were missing before.
- **A copy of a slab, of a wall or of a whole storey has its bars**, cages and layers too. Before, bars written as parts of their
  concrete were left behind without a word. "Details" of a bar say its diameter, steel, length, mass and what it lies in.
- **Reinforcement that you can see through the concrete**: "View" of a model with bars has buttons that make the concrete a shadow
  and give the bars colours by diameter, position, steel, or bottom, top and stirrups. Bars are smooth lines from afar and tubes
  near by. The first touch takes a bar, the second one all bars of its position, the third one all bars of that slab or beam. The
  card has the position, the sketch with the dimensions, the steel, the length, how many there are and their mass.
- **"Reinforcement schedule"**: positions with their shapes, the steel of each element, how to cut the bars out of those that are
  sold with the least waste (of one length or of several, "10; 12"), and what to buy: bars, tying wire, chairs, spacers. As a table (ODS or Excel, every sum a formula), as
  a sheet with sketches (DXF) and as a file for a bending machine (BVBS). A touch lights up the bars of a line, "More" keeps the
  numbers of the positions for good and tells what has changed since the last saving.
- The length of a bent bar is the length to cut: a corner that is drawn sharp counts as bent round its mandrel. The bill of
  quantities has the same length.
- **"Lay the bars"**: touch a slab, a wall, a column, a beam, a footing or a stair and it gets its bars: both nets with U-bars round the
  edges and the openings, columns that go on into the next storey, beams over all their supports, baskets of footings. Diameter,
  step and cover are numbers to change; without any the least that SP 63 allows is proposed. What will come of it is told first:
  bars, kilograms, where there is less steel than before, how many bars go on into a neighbour and how far. All elements of one size can be laid at once. Bars find a free place
  among those that lie there, and lie anew when the concrete changes, in the same step of the history. A bar that you move stays
  where you put it. The strength is not reckoned.
- **A walk through the house**: "View", "Walk". You stand before the front door with your eyes 1.6 m over the ground. The left
  thumb walks, a finger on the rest of the screen looks round, a touch of the floor goes there. Doors open before you, stairs are
  climbed step by step, walls, columns and beams stop you, and where the head would not pass the height is told. Over the picture stand the
  storey and the room; another storey or a room is reached from a list at once. A touch of a wall opens its card. "Through walls" is
  for a model in which a door is missing. The keys W, A, S, D and the arrows walk as well.
- **A finger need not hit a thin column**: a touch beside an element selects the nearest one, "Other (2 of 4)" in the card takes the next
  one under the finger, and a touch of nothing says so.
- **"Find element"**: a list of all elements with a search by name, mark, storey, kind or GlobalId in your language. A row shows its element
  large, with what stands before it gone or its lines through the walls. "Only" and "Fit" show what is left as large as the screen lets.
- **Bars of stairs, in models of any program**: the shape of each flight is read from the body, in one that turns over landings too, with the
  landings that are poured with it. The lower bars follow its underside, the upper ones go from both ends, bars that would tear out of an inner corner cross in it,
  and all are tied into the slabs beside. The set of drawings has each flight from its side with its steps, its bars and a section.
- **Additional bars over the columns** of a slab without beams, or under those that stand on a raft: between the bars of the net, in its layers.
  How far they go is reckoned from the span or typed.
- **"Check the reinforcement"**: bars in one another, bars through openings and pipes, out of the concrete, longer than what is
  sold, bent too tight. By SP 63 (Russia) too, when asked: cover, laps, gaps, steps of bars and stirrups, too little steel, each
  with its clause. All bars of one column and one beam are one line, with the shift that frees them; a touch shows the place, one
  button makes notes of them. The same findings come with "Check the model".
- **"Sizes"** of a slab, a footing, a column, a pile or a beam, in the models of other programs too: the thickness or the section, what stays
  where it is, this one or all that are like it. Bars go with the faces and ties get their new length, openings go through again, and the
  tables of the element tell the new size.
- **"Class of concrete"** of one element or of the whole frame, in the material and in its properties.
- **An opening in a slab** or a footing: a touch or two numbers, a rectangle or a circle, right through or as deep as you say.
- **What will change is told before it changes**: concrete and steel before and after, the walls and beams that the new face runs into and
  by how much, what the checks of the model would find. Nothing beside it is cut without a word. An element that was changed after the
  calculation says that its strength is not checked.
- **A house of SIKKATU says at saving which edits SIKKATU makes again** by itself and which it only lists.
- **Every bar is drawn.** Bars with sharp corners, with rounded polygons or with an odd start and end were missing before.
- "What has changed" sums the bars up by what they lie in: "Slab of level 2: 42 Ø12 before, 48 now", not one line for each bar.
- **Axes of the building** (IfcGrid) are drawn on a plan and a cut, and a measurement snaps to them.
- **Hours of sun**: how long the sun shines into each window on a day, with the shade of the house itself.
- **`.ifczip`** opens without unpacking.
- **Notes go out in BCF 2.1 or 3.0**, to another program or into a folder. The notes of a model have the button too, not only those of
  a drawing. Both versions are read.
- "Check" of a model looks at the rules of its geometry too.
- **Snow that lies in several ways**: loads and results of SIKKATU, version 2 of their files. Even snow and snow on one side of the
  roof stand in the place of one another and are never added up.

- **Our own stairs are a plate of 150 mm under the steps**, with landings as thick, and no longer blocks down to the floor: the concrete, the
  boards and the bars are those of a stair that is built.

### Pipes and ducts

- **"Find the way"**: a run leads itself to the fixture that you touch, round columns, beams, stairs and other pipes, up to three
  ways to choose from; a drain always falls.
- **A fixture that is moved no longer carries the riser along**: only its own branch is laid anew.
- **"Check networks" lists what it finds by kind** and lights it up: drains that rise or fall too little, hot and cold water too
  near, bends and pieces that cannot be put together, fixtures without water or drain. Ends that touch a pipe get a tee with one button.
- In "Clashes" the run that can yield is moved: a drain keeps its slope.
- Sleeves in slabs stand 30 mm over the finished floor, and steel sleeves can be chosen.
- A bend that had to be made smaller than its system wants is told.

### Fixed

- **A number beside Arabic or Hebrew words came out backwards** in a PDF, on a print, in the 3D view of a drawing and in the
  pictures that an agent asks for: "94.4 م²" stood there as 4.49. The screen of a drawing was right. A PDF that 1.5.0 made of a
  drawing with Arabic or Hebrew words should be made again.
- The check of a model took two braces that cross one another for the same one twice and advised to delete one of them.
- Colours that were chosen in "View" did not come while something was lit up, by a check or a note. An element that the colours leave pale
  can be touched now, when nothing coloured stands behind it.

### The app

- **Thai**: the whole interface, the messages of the core, the sheets, the schedules and the reports, the names of the ready elements and the
  README. The names of rooms are those that SIKKATU knows, so a house sketch in Thai is read there. In the settings: ไทย.
- **A second touch of the same place selects what stands behind**: a column between walls, a pile under a slab. The screen tells which of how
  many is selected.
- **The last line of the settings says which build this is**: `v1.5.0`, or how many changes after it and from which day. A touch
  copies it, to be sent along with a report of what is wrong.
- **The beginner's guide has 56 pages**, 14 of them new: the walk, finding an element, hours of sun, walls and rooms of any plan, a PDF as a
  drawing, and a chapter about reinforced concrete. It is in Thai too, and all its pictures are of this version. The README has four new
  clips and shows the app at work in Thai as well.

## 1.5.0

The loads of a house and the results of its calculation over the model, PDF at an exact scale, notes on drawings with photos
and voice, and a guide for beginners.

### Loads of a house (new)

- **Who carries how much**: columns, beams, slabs, footings and piles in the colours of a scale, each with its number. **What
  lies where**: a layer on a slab and a wall on a beam stand as high as they are heavy. **Where the weight goes**: streams from
  the roof down to the piles, as thick as the weight in them.
- By load cases, combinations and storeys. A tap tells what a number is made of, by which document, and what else lies in the
  same place. A wall, a stair, a water tank or a grand piano tells what it weighs and who takes it.
- SIKKATU writes the loads beside the model (`model.loads.json`) and the app finds them by itself. The columns, the piles and
  the load cases with their sources are saved as a table (`.ods` or `.xlsx`).

### Results of a calculation (new)

- **How much of its limit each part has used**; **how the house settles and bends**, drawn larger than it is; **diagrams** of the
  moments and forces along beams and columns; **maps of the moments** in the slabs. At worst, or by combinations and storeys.
- The conclusions stand first, in plain sentences. What the calculation has not checked is said beside the numbers and on
  every picture; a part that was compared with no limit is pale and not green.
- A tap on a diagram or a slab tells the numbers of that place. What lies inside a support is grey and does not count: norms
  take the force at its face.
- SIKKATU writes the results beside the model (`model.results.json`). Checks, forces, slabs and piles are saved as a table.

### PDF and print at an exact scale (new)

- **A frame of paper lies on the drawing** and a finger moves it: what is in the frame is on the page. At 1:50 a metre is 20 mm,
  measured in two other programs for drawings in millimetres, centimetres, metres and inches. A ruler of 100 mm at the foot of
  the page shows whether the printer kept the scale.
- A0 to A5, Letter to ARCH E. A large drawing goes over several pages with marks for gluing. The paper sheets of a drawing come
  out one by one or all in one file, by their own print settings. In colour, black or grey.
- Arcs stay arcs, text can be searched and copied in every script, layers can be switched off, and a reader of PDF that
  measures knows the scale. The files are PDF/A.

### Notes (new on drawings)

- **At a point, a cloud, an arrow or a freehand line you write what is wrong**, with photos that you can draw on, with your
  voice, for whom it is and by which day. Answers, "done" and a list of all notes.
- They lie beside the drawing, which is not changed. They go out as a PDF with a picture of every place, or as BCF 2.1, which
  other BIM programs read. The place where a photo was taken is removed from it.
- **Notes of a model** have the same list, photos and voice. A pin with a number stands on the element and is seen through the
  walls; a tap opens the note.

### Guide for beginners (new)

- **The first steps in pictures**, 42 pages: opening, measuring, drawing, printing, notes, a house in 3D, sections, bills of
  quantities, comparing, clashes, loads and results. Four PDF files, in English, Russian, Chinese and Spanish, beside the APK of
  this release.
- The README shows the app at work, in the same four languages. Everything that the guide and these clips are made of lies in
  `docs/guide`.

### Fixed

- The icon of the app brings back the screen that was open. It closed a note that was being written, or any other screen above
  the drawing. A note that was not finished is offered again, even after Android has closed the app.
- A second note in a model could not be added, and the element of a note stayed red after it.
- Notes of a model that was opened from another app were lost.
- Messages of the 3D screen were hidden by an open panel.
- The bars of both screens have icons of one style, and the cards over a drawing or a model are round at every corner.

### Installing

- Installs over 1.4.0 and 1.4.1 with all your drawings. From 1.3.5 and older, Android asks to remove the old version first, and
  that deletes the drawings made in the app: save them before with "My drawings as ZIP".
- The app asks for the microphone when you record the first spoken note, and not before. Photos are taken by the camera app.
- Android may ask once more which app opens drawings and models.

### Local API and library

- New for models: `loads` and `results`, which are also fields of `view` and `show`.
- New for drawings: `plot` and `save_as_pdf`; `add_note` at a place of a drawing with shapes, photos and voice.
- New for both: `edit_note` and `note_file`.

## 1.4.1

Tools that correct a drawing with a finger, two versions side by side, a 3D view in colours, and clashes found before the
building site.

### Tools for drawings (new)

- **Trim, extend, round or cut a corner, parallel line, stretch, mirror.** While the finger is on the sheet, red shows what
  will go and green what will come; lifting the finger does it. One slide across many lines trims or extends all of them.
- **A magnifier at the finger** shows the place that the finger covers, three times as large: for these tools, for drawing,
  measuring and moving. The View panel switches it off.
- **Many objects at once**: a frame from left to right takes what lies inside, from right to left all that it touches; a long
  press, taps and "Similar" do the rest. Then one step moves, turns, copies, mirrors, joins or deletes them, makes a block
  of them, or changes their layer, colour, linetype and lineweight.
- **Dimension of an object**: touch a line, an arc or a circle and pull the dimension out of it. Length, radius, diameter,
  arc length, and the angle or the distance between two lines.
- **Find and replace text** in labels, attributes, tables, dimensions and blocks. **Count blocks**, with those that lie
  exactly on one another; the count is saved as a table.
- **Circles and arcs made of lines**: some programs save every curve as a chain of short lines. A tap chooses the whole
  circle or arc, and one button turns it, or all of them, into real ones, inside blocks too.

### Compare versions (new)

- Two releases of a drawing or of a model in one picture: added is green, removed red, changed amber. One edit is one entry:
  a moved wall stands with its door, the walls that end at it and the new areas of the rooms. A tap goes to the place.
- "This file as it is saved" shows what you have not saved yet. The list is saved as a table (`.ods` or `.xlsx`).

### Clashes and requirements (new)

- **Clashes**: pipes, ducts and cable trays that run into beams, columns, walls and each other, in one model or between two
  files. One straight run is one entry: how deep it goes in, where in the beam, and how far to lower, raise or shift it to
  be free of everything around, with a button that does it. "Meant to be so" keeps an accepted one out of the list.
- **Requirements (IDS)**: the model against a file of requirements (`.ids`, the open standard of buildingSMART) or against
  the built-in "Basic check of a house". It says what is missing and where, and fills in a missing value for all elements
  at once. All 334 official test cases come out as they should.
- Both are saved as a table or as notes (BCF) that other BIM programs read.

### 3D view

- **"View"** hides a storey, a kind of elements or one element, or leaves only it.
- **Colours** by storey, material, type, a measured size or any property of the file. Numbers get a scale with a legend and a
  limit of your own: when a calculation wrote it into the file, it shows how much of its strength each beam uses. The
  coloured elements are saved as a table.
- **A cut in any direction**: upright or slanted, parallel to a wall, a floor or a roof that you tap, together with the
  section by height.

### Fixed

- A dimension from another program stayed where it was on the screen after it was moved, turned or copied.
- A copy of a 3D polyline or of a block with attributes lost parts when it was saved as DWG.
- An elliptical arc could be drawn on the wrong side.
- A DXF older than R12 was saved with a version that other programs do not open.
- Old polylines with arcs, splines and ellipses are measured along the curve and not from corner to corner.

### Installing

- Installs over 1.4.0 with all your drawings. From 1.3.5 and older, Android asks to remove the old version first, and that
  deletes the drawings made in the app: save them before with "My drawings as ZIP".

### Local API and library

- New for drawings: the edits `trim`, `extend`, `fillet`, `chamfer`, `offset`, `join`, `stretch`, `replace_text` and
  `make_circles`; `targets` for an edit of many objects; the questions `select`, `find_text`, `preview` and `line_circles`.
- New for models: `clash`, `ids_check`, `paint`, `color_options`; `color_by` takes any property and values that come with the
  request; `section` takes a plane turned any way. `compare` works for both.
- A token that only reads can no longer write notes through `as_notes`.

## 1.4.0

A bill of quantities, a drawing under the finger that no longer freezes, DWG files that other programs open, and a house
sketch that is answered on the screen.

### Bill of quantities (new)

- **What the model has, counted**: walls, slabs, roof, windows, doors, frame, stairs, pipes, ducts, equipment and rooms of
  the model or of one storey. Elements of the same type, material and size are one row: pieces, metres, m² and m³. A tap
  on a row lights its elements up.
- **What has to be bought**: the waste is added in percent, for each kind its own. The app begins with 5 % for concrete
  and masonry and 10 % for what is cut to a size; the numbers are yours to change and stay on the device. What was
  measured stands beside it as it was.
- **Saved as a table**: OpenDocument (`.ods`), the open format of LibreOffice; Excel (`.xlsx`); or plain text (`.csv`).
  The sums and the waste are formulas: change a percent in the table and it counts again. A sheet lists every element
  with its `GlobalId`.
- Every volume of the two sample houses is that of IfcOpenShell; the lengths of 2206 pipes and ducts in three models of
  Revit are within 1 % of those written there.

### Speed

- **The app does not freeze.** The screen no longer waits for a picture that an agent asked for, a large file or a folder.
  A drawing of 170 000 objects shows a new line after 0.2–0.3 s (3.3 s before) and has 20 steps of undo (one before); the
  bodies of a 27 MB model are ready again 19 ms after an edit (3.8 s before).
- A DXF of 40 000 lines opens in 0.16 s (8.2 s before), one of 170 000 lines in 0.72 s (148 s before).

### Your work is kept

- **Edits survive** the app being taken out of memory: a copy is kept until they are saved or given up, and the app offers
  it when it comes back. A turn of the tablet, another language or larger letters leave the open drawing alone.
- Another file asks about unsaved edits before the drawing is closed. A cancelled "Save as" or a picture saved after it is
  no saved drawing. "Save" in an exchange folder does not write over the edits of another day.

### Drawings (DXF / DWG)

- **DWG is written for good, not as an experiment.** Every DWG is read back after it is written and its objects are
  counted. LibreDWG read all 460 test files that the app wrote, with the same objects.
- **A damaged or half-downloaded file says so.** It opened as an empty sheet or without a part of its objects, and some
  damaged ones closed the app. A drawing with a password and one older than R10 say what they are.
- **Shown as it is**: arcs of polylines, splines, hatches, multilines, leaders and turned arrays stand where they belong;
  fills, faces and dimensions have their own colours; the values of attributes (marks of axes, title blocks, numbers of
  doors) are drawn; what is invisible or on a frozen layer is not. What cannot be drawn yet is named when the file opens.
  A binary DXF opens.
- **A hidden layer does not answer** a touch or a snap.
- **"Overall size" is tidy**: each size looks for a place of its own, never over another number or a name, and more of them
  come as you look closer.
- An area is in square metres, a measurement in the unit of the drawing and to its thousandth.

### House sketch for Sikkatu

- **A room is one thing**: it moves, turns, mirrors, is copied and deleted with its name, its doors and its windows. A
  storey can be made from another one.
- **A photo, a scan or a page of a PDF lies under the sketch**, one for each storey. A line along a known size puts it to
  scale and straightens it.
- **The variants of a plan are answered on the screen**: stars, a choice and remarks at places. The answer lies beside the
  sheet as `NAME.answer.json`.
- The areas and the sides of the rooms are written at any zoom, the name of a room stays inside it.
- The sketch is read as Sikkatu reads it (its PR 3.13); the units that it suggests are set in one tap.

### IFC models

- **"Details" measures the body**: a wall under a roof, a pitched roof and a room in an attic have their areas, and a
  volume is without the openings.
- **A stair of another program is measured** and checked by the norms of Thailand or Russia.
- Another type and another storey are chosen from a list by name; the forms have words in place of codes.

### Installing

- **From now on a new version installs over the old one.** The APKs of the GitHub releases are signed with one permanent
  key; up to 1.3.5 every version had a key of its own. So the step to 1.4.0 is the last one where Android asks to remove
  the old version first. That deletes the drawings made in the app: save them before with "My drawings as ZIP".
- The APK of a release is a release build and no longer a debug one. How to check its signature: `docs/SIGNING.md`.

### Interface

- The texts of the screens are written anew in English, Russian, Chinese and Spanish.
- Undo and redo lie over the sheet. The panels fit a phone.
- A file that does not open says why.

### Local API and library

- New: `takeoff` (the bill of quantities, JSON or CSV), `sketch_copy_storey`, `with_parts` of the edits of a room,
  `hidden_layers` of `pick_at` and `snap_at`, a stair measured by its body in `stair_measure`.
- Each document has a lock of its own: whoever reads a document is not held up by an edit of another one, and the token
  that only reads cannot edit.
- `acadrust` 0.6.9 (0.5.5 before), `serde_json` 1.0.157.

## 1.3.5

Fixes after checking 1.3.4 and comparing it with Sikkatu (`main` `ab8b066`).

### Drawings (DXF / DWG)

- **Every record of a saved drawing has a handle of its own**: the application `SKT` of a house sketch, standard
  linetypes and the identity of `set_xdata_guid` were written with handle 0, and strict readers (ezdxf) refused the
  file. Every save now gives a handle to any record of the tables that has none; handles that are there stay.
- **A broken file is an error, not a crash**: a file whose error message held a NUL byte closed the app (the
  translation of texts and the 3D viewer open files this way). The message now comes back as an error.
- **House sketch as Sikkatu reads it**: a door or a window is judged by its middle, up to 300 mm from a side of a room
  of its storey (Sikkatu's `opening_reach_mm`), so a sketch of another program with openings between the rooms passes;
  a label the person set to "Other" is a choice, not an unknown kind; two new kinds, **Dining room** and **Stair** (a
  room of a stair counts as the stair to the storey above).
- **"Send to Sikkatu"** checks the sketch first and asks before sending one Sikkatu would refuse; "Share…" is always
  offered after the project folders; what it writes is a copy and the drawing stays unsaved if it was.
- **A new house sketch opens on a sheet of 40 × 28 m** and says to begin with "Plot", then "Room": it opened on the
  1 × 0.7 m sheet of an empty drawing, where a plot drawn across the screen was too small for the check ("the units of
  the drawing are suspect").

### IFC models

- **Walls stopped at columns are not gaps**: `space_not_closed` no longer warns where walls stop at the faces of a
  column (as Sikkatu and structural models draw them), or go on along the same line across one. A wall stopped in the
  open is still found (53 warnings on the house of Sikkatu before, none now).
- **A raft written as `IfcFooting` carries a floor**: `space_no_slab` takes a footing whose top is at the floor, and
  looks under the point of the room farthest from its sides (the middle of the box of an L-shaped room can be
  outside it).

### Interface

- The messages of the translation of texts, of saving and of links are in the four languages; the language list
  says its title, "System default" and "Cancel" in the language of the interface and in English, so a person who
  picked a language by mistake finds the way back.
- The splash screen is WebP: the APK is about 1.9 MB lighter.

### Local API and library

- **A copy is not a save**: `save_as_dxf` / `save_as_dwg` / `save` of a session opened from a file to another name
  answers `copy: true` and leaves `unsaved` as it was; a save over the source, or of a new session, saves it.
- `docs/API.md` has a row for every operation and every action (`ping`, `notes`, `add_note`, `resolve_note`,
  `delete_note`, `standard_sets`, `wall_elevations`, `wall_sheets`, `stair_measure`, `section_bands`, `show` and its
  queue, `palette_add`, `run_directions`, `add_covering`, `add_penetrations`, `duplicate_storey`, `stair_fit`,
  `build`, `sketch_add`); a test keeps it so.
- The Intent transport writes a reply only outside the app's own data (its settings and databases), into the API
  directory or any other place.
- CI runs `cargo clippy ... -- -D warnings`, and the host tests are built without LTO (the same optimised code, in a
  fraction of the time).

## 1.3.4

### Drawings (DXF / DWG)

- **Paper sheets**: "Model / sheets" in the view panel lists the layouts of the drawing with the scales of their
  viewports. A sheet is drawn as AutoCAD draws it: its frame, title block and notes, and the model through each
  viewport at its scale, cut at the frame of the viewport, without the layers frozen in it. On a sheet you look,
  measure in paper units and pick: an object of the model seen through a viewport opens in the model with "Show in
  the model". Edits are made in the model.
- **Text where the file puts it**: TEXT follows its horizontal and vertical alignment and its alignment point (centre,
  right, middle, top, bottom, aligned, fit); MTEXT its attachment point, line spacing and width. Axis marks stand in
  the middle of their circles, names and areas in the middle of their rooms, as in AutoCAD and ezdxf. A note wider
  than the width of its MTEXT is wrapped at spaces, a word is never cut. Each row of a text of several rows is aligned
  by its own width.
- **The real height on the screen**: capitals are as high as in the file at any zoom (they were a third of it, and
  never smaller than 18 pixels, so labels ran into each other on a whole sheet). A label smaller than 3 pixels is drawn
  as a thin frame, as other CAD programs do. Stretched text (fit, aligned, the width factor of the style) keeps its
  width.
- **Tables written by other programs** get the text height of their cell style or table style when a cell has none of
  its own (a table of acadrust came with 0.18 mm letters).
- **New notes do not wrap**: an MTEXT made in the app or by a leader has no width unless one is given (the library put
  10 units there, so a note of a few words wrapped after each word in other programs).
- **Highlight and isolate on drawings**: a program that asks to `show` elements of a sheet with `highlight` or
  `isolate` now gets them: the entities with those GlobalIds glow, the rest fade; "Show all" brings everything back.
- **House sketch for Sikkatu**: "New drawing" → "House sketch" makes a drawing on the layers Sikkatu reads, with tools
  for the plot, rooms (by two corners or by points, with a name from a list of kinds or your own), doors, windows,
  stairs, the entrance and north, on a grid of 10 cm, for up to three storeys. "Check" shows what Sikkatu would refuse
  or warn about (an open outline, a room outside the plot or over another, a room without a name ...) and marks the
  places on the sheet; "Send to Sikkatu" puts the file in the API folder of a project or shares it.
- **Tablet measurements**: "FPS test" on the drawing writes the time of each frame, of each touch and of each snap
  (average, p95, worst) and the peak memory to a JSON file.

### IFC models

- **Take walls over**: walls of other programs (a house of Sikkatu, ArchiCAD, Revit ...) become walls of SikkatuCAD
  in one step: corners and tees join, "Wall layers" and "Split wall" work on them, and the walls that stand on a moved
  wall follow it. A wall keeps its GlobalId, name, property sets, openings and layers; a top under the slope of a roof
  is kept with both heights. A wall that cannot be taken (no straight axis, a body that changes thickness, a gable) is
  left as it is, and the reply says why.
- **A new version of the model**: the 3D view notices that a program replaced the file it was opened from. Without
  edits it reads it again quietly; with edits it asks "Open new version" (the edits are lost) or "Keep mine". Its FPS
  test also writes the time to the first frame and the peak memory.

### Interface

- **Spanish (Mexico)**: the whole interface, the messages of the core, the palette, the names of rooms
  ("Espacio 1"), the wall sheets for the factory and the README in Spanish of Mexico (*recámara*, *trabe*, *losa*,
  *plafón*, *contacto*, *apagador*; «tú»). "Español (México)" in the settings, and a Spanish system in any region,
  give numbers with a decimal point (1,234.5) and dates as DD/MM/YYYY. Fields take a decimal point or a comma.

### Local API and library

- **One lock for opening and the operation**: a request that names a `file` opens it and runs under one hold of the
  table of sessions, so requests in parallel threads on more files than the four kept open never answer
  `no_session` (8 threads × 40 calls on 8 files lost 5 of 320 before).
- **`view` and `view_set` draw linetypes with their dashes** (the pattern × `$LTSCALE` × the scale of the entity, as
  the screen does) **and the lineweights by default** (`"lineweights": false` for the old one-pixel lines).
- **Scene**: a `TEXT` primitive is one row from the left end of its baseline after the alignment; `w` is the width a
  row must have when its letters are stretched or measured.
- **`new_dxf {"template":"house_sketch"}`, the action `sketch_add` and the operation `sketch`**: the house sketch
  for Sikkatu through the API, with the checks of Sikkatu's `sketch.read`.
- **`lang: "es"`** for `palette`, `add_wall`, `set_wall_layers`, `add_spaces`, `wall_elevations` and `wall_sheets`.
- **`add` of an MTEXT** takes `width` (the width to wrap at).
- **`layouts`** lists the paper layouts of a drawing; **`scene` with `"layout"`** gives the scene of one, with
  `paper_handles` (the entities of the sheet itself).
- **`take_over_walls {targets?}`** (an operation and an action of `edit`): the reply has `taken` and `left` (with
  `why`); `SKT_Wall` gets `HeightEnd` for a sloping top.
- `tools/export_translation_csv.py`: every text of the app with its English and its translation, for a native
  speaker to review.

### Known limits

- A viewport is cut by its rectangle (a viewport clipped by a polygon shows its rectangle); a text is shown or left
  out whole. `view` and `view_set` draw the model only.
- A gable wall (a top of two slopes) and a wall whose body changes along its length stay walls of the other
  program; a wall with a sloping top is not split yet.
- The house sketch has no arcs; a room is a polygon.

## 1.3.3

### IFC models

- **Back to the app by its icon in the taskbar**: the edits of the model that were not saved, the camera, the selection
  and the highlight or isolation of elements are kept (they were kept only when coming back through the list of
  recent apps). The viewer that the system closed hands its session to the one that comes back, whichever of the two
  the system handles first. The highlight and isolation also come back when the screen is made anew.
- **Files panel of the 3D view**: the same Save buttons as at the end of "Edit".
- **Measuring in 3D**: distance, angle and area, the same three tools as on the drawing sheet, at the top of "Edit". A
  finger aims at the model (the point is drawn to a corner of the element when it is near one), a small window beside
  the finger shows the numbers as they would be, lifting the finger puts the point down; two fingers keep the camera.
  Distance gives the shift in X, Y and Z, the length in plan and the slope; angle is taken in space; area is that of
  the surface the points span, and the line says when the points are not in one plane. A button lets one finger turn
  the view instead of aiming.
- **Stairs by the step rule**: the going follows 2 x riser + going = 600–640 mm within the norms of the country, so a
  Russian storey of 3 m gets 16 risers of 187.5 mm and a going of 255 mm; the opening in the slab above is as long as
  the headroom of the norms needs.
- **Sections show the layers of walls** in the colours of their materials, in the 3D view on the screen as well.
- **Drawing a run**: the core checks the run after every corner and names a corner it would not lay; the "+" of a port
  is not shown where no piece can start (a wall right in front of it).
- **Notes**: a note on the selected element with a picture of the view; markers over the elements of open notes.
  Notes of other BIM programs keep their comments, labels, viewpoints and documents when SikkatuCAD adds or resolves
  one; the files pass the official BCF 2.1 schemas.
- **Build** takes a large model description as a file.

- **Sleeves as on site**: water, sewage, drainage and refrigerant lines through walls and slabs get a sleeve: the
  smallest PVC-U pipe of the palette (TIS 17, classes 5, 8.5 and 13.5) whose inside is 5 mm or more larger than the
  pipe; the opening is the outside of the sleeve, through a slab the sleeve stands 20 mm over it. The sleeve is an
  element of the model with its size, length and material, made again when the run moves; the table of openings
  names it.
- **Wall sheets for the factory (DXF)**: every wall with openings as a sheet: the elevation, doors and windows, the
  openings and sleeves with marks, dimensions from the start of the wall and from the floor, and the table of marks.
  The words of the sheet in English, Russian, Thai or Chinese, whatever the language of the app.
- **All scripts in the drawing**: text of drawings and models is shaped for every script the device has fonts for;
  Thai and the scripts of Europe, the Caucasus and the Middle East are built in.
- **Standard property sets**: the sets and quantities of the IFC standard (IFC2X3, IFC4, IFC4X3) for every element:
  "+" in a set of the standard picks a property and offers its allowed values; walls, slabs and rooms carry their
  base quantities, kept up to date.
- **Runs**: a turn is a bend the system really has (sewage 15–87.5°, water 45 and 90° …); "Length" takes the next
  piece in metres; the direction under the finger snaps to the bends of the system; "Undo point" takes back the whole
  last tap. A run can be laid along the selected wall at the right distance from it and moves with the wall.
- **Elements on walls and ceilings**: wall units, radiators, washbasins, boards, sockets hang on the selected wall,
  cassettes and lights go under the ceiling, a sink on top of a cabinet; they move with what they are on and pull
  their pipes.
- **Walls that follow**: moving a wall stretches the walls joined to it; their doors and windows stay where they are.
- **Slab, floor and ceiling by a room**, following the walls; **copy of a storey** above or under with all its elements,
  connections and rooms.
- **Stairs**: straight, L and U stairs with equal risers by the norms of Thailand or Russia; "Stair numbers" checks
  risers, going, width, headroom and the arrival; a stair that does not fit says what would; the slab above is cut over
  the stair and the cut follows it. "Check model" finds gaps in the walls around rooms, too little headroom and a
  blocked arrival.
- **Build in one request** (for agents) and **notes** kept beside the model in BCF, which other BIM programs read.

- **Walls that join**: a new wall goes onto the end or the side of a wall within 8 cm of it; corners are mitred, a
  wall into the side of another stops at its face, and the model says which walls meet where (the way other programs
  read it). Moving or deleting a wall makes its joins again. A wall can be drawn on its middle line or on its left or
  right face, and made of layers in millimetres: every layer is a material (from a list of about twenty: precast and
  cast concrete, AAC and concrete block, brick, timber and steel frame, mineral wool, EPS, XPS, PIR, membrane, a
  ventilated gap, plasters, gypsum board, fibre cement, facing brick, stone, porcelain stoneware, tile, composite
  panels, wood cladding, or any name typed) and its thickness. The wall types of the palette (precast panel, panel
  with insulation, AAC block, brick, block with insulation, ventilated facade, block and drywall partitions) are only
  starting points: their layers open in millimetres and are changed before the wall is made. A build-up can be saved
  as one's own wall type and is kept for the next starts. "Wall layers" changes the build-up of a wall already drawn;
  its corners and the openings for runs through it follow. "Split wall" cuts a wall in two where asked; its doors and
  windows stay where they are. Two walls that cross are named in the reply, not cut by themselves.
- **Rooms from the walls**: "Rooms" finds the rooms of a storey from its walls and makes them in the model with a
  number, a name ("Room 1"), area, perimeter, height and volume. When the walls change, the rooms are made again in
  the same step and keep their numbers and names; two rooms that became one keep the larger one's. Where rooms are
  open to each other, "Room boundary" draws the line between them. Rooms made in another program are left alone
  unless taken over.
- **Details**: "Details" with an element selected shows its numbers: a wall's length, thickness, height, area with and
  without openings, volume and layers; a room's area, perimeter, height and volume; a slab's area and thickness; a
  pipe's size and the length of the whole run.
- **Check model** knows more: an opening for a run nearer than 300 mm to a door, a window or the end of its wall; two
  such openings nearer than twice the larger; layers that do not add up to the wall's thickness; a room without a slab
  under it; a ground floor without an entrance; a room that cannot be reached through doors; furniture in front of a
  door (0.9 m by default, or 1.5 × 1.5 m for a wheelchair, asked before the check).
- **Openings for runs** take the gap of each system from the palette (water, sewer, condensate, refrigerant, air,
  cable: 20 mm round the pipe), join close openings by the rule "nearer than twice the larger" and always give the two
  pipes of a refrigerant pair one opening; each opening says what it is for, whether it takes a sleeve and whether it
  is locked. "Table of openings" is now in the columns of SIKKATU (mm from the start of the wall's line and from the
  floor of the storey; the slope of a run through a wall from the horizontal).

- **Check model**: a new button next to "Check networks" lists what is wrong with the model itself: walls that cross
  in their middles, a wall that stops 30-250 mm short of another, a wall that goes on from another with a small kink,
  overlapping openings, furniture and equipment that overlap, the same element twice in one place, an empty storey,
  a derived element whose source is gone, a run through a wall or slab without an opening. A tap on a finding lights
  its elements up.
- **Openings for runs**: "Openings for runs" cuts an opening in every wall and slab that a pipe, duct or cable tray
  passes without one: its size is that of the run plus a gap, round for a round pipe or a rectangle (for all, if
  asked), close openings can be joined into one. The openings follow the run: it moves, they are made again in the
  same step; it is deleted, they go. "Table of openings" saves them as a CSV table (where in the wall: along its
  axis and up from its bottom; in a slab: x and y), for the factory of the walls and for marking on site.
- **How a door opens**: the form of a door has the kind of opening (swing left or right, double, pendulum,
  sliding, folding, rolling, revolving, other); it is written into the model the way other programs read it, and
  read back.
- **A palette of your own**: "Own palette" in the palette adds ready elements from a file in the format of the
  built-in palette (for example the units you use, with the sizes of their data sheets); they appear in their
  sections and are kept for the next starts. A file with a mistake is refused with what is wrong.
- **"+" at the free ports**: a selected element with free ports shows a marker in front of each; a tap on one
  starts a run from that port, with its size and system.

- **Properties are changed where they are shown**: in the property panel of the 3D viewer a row with a pencil (the
  name, an attribute, a value of a property set or a quantity) opens a box of its kind (text, number, whole number,
  yes / no) with the value in it; the value is written back with the type the file gave it. A property of the
  element's own set can be removed there, "+" on a set adds a property to it, "Add property" makes one in any set
  with a chosen type. A value that comes from the element's type is written to the element and overrides it.
- **A tee into a pipe or duct** from the screen: with a straight segment selected, "Tee here" and a tap on the
  segment cut it in two and put a tee there (or "Numbers": the distance from the start of the segment). A new run
  starts from the tee's free port ("Start from the selected element" with the tee selected).

- **Up and down with a finger**: the card of a move or a copy has "Along the floor" and "Up and down"; with the
  second, one finger carries the ghost up and down the Z axis of the element. The axis (a dashed line through the
  middle of the element, from under its bottom to over its top, with a "Z" at its end) is drawn from the start of the
  move, lit while the finger carries along it, together with the way from where the element stands; a turn shows the
  vertical line it turns about. Seen from straight above, up and down cannot be told: the app asks to turn the view.
- **Move, copy and turn with a ghost and live numbers**: while an element is moved, copied or turned, a translucent
  ghost in the accent colour shows where it goes (through walls too), before anything is written. A card at the
  bottom shows the numbers live and takes them typed: for a move X, Y, Z of where the element will stand and the
  shift; for a copy the shift and the number of copies (a ghost per copy); for a turn the angle (with steps of
  ±15° and ±90°) and the axis point, which a tap on the model moves. One finger carries the ghost (or the axis), a tap
  puts it at the tapped point, two fingers keep the camera. "Apply" writes it as one step, "Cancel" and Back write
  nothing.
- **Placing an element and drawing a run with a ghost too**: an element of the palette or a class stands as a box of
  its size on the plane where it will be, before it is added; one finger carries it, a tap puts it at the tapped
  point, and the card shows X, Y, Z (the height of its base) and the turn live, with steps of ±90°; "Place" adds it.
  A pipe, duct or cable tray being drawn shows its pieces between the corners and, thinner, the next piece up to the
  point under the finger; a tap adds a point, the card shows X, Y of the next point, the number of points, the
  length of the next piece and of the whole run, and "Add point" / "Remove point" work on it; "Done" lays the run out
  as before.
- **A model of the app's own keeps its edits**: a model made with "New 3D model" is written back into its file in
  the app's Drawings folder after every change, as a new drawing is, and when the viewer is left or goes to the
  background; it has a "Save" button of its own. Other files are only written with "Save as IFC", and leaving them
  with unsaved edits still asks.
- **The tools of Edit as a strip on the right**, if the person wants them at hand: "Strip on the right" in the Edit
  panel puts them in a narrow column of icons without labels (a long press shows what a button does); the Edit
  button shows and hides it, "Panel with labels" at its top brings the panel back. The choice is kept.

- **The README in the app** describes the IFC tools as they are now (walls, rooms, stairs, runs, openings and
  sleeves, palette, notes, checks, measuring, ghost and Z), in English, Russian and Chinese.

### Drawings

- **Measuring**: a finger aims (snapping to the drawing as before), the numbers show in a small window beside it and a
  dashed line runs from the last point, lifting the finger puts the point down; two fingers move and zoom the sheet
  (one finger used to move it, and a tap put the point down).
- **Move in a drawing with live numbers**: the object being moved stays as a ghost where it will go, also after the
  finger is lifted, and the card at the bottom shows the shift X, Y and the distance live (in drawing units) and takes
  them typed; more drags add to the shift. "Apply" moves it as one step, "Cancel" and Back leave the drawing as it was
  (before, every drag was written at once).

### Look

- **Dialogs in the colours of the panels**: every dialog (the forms of Edit and of the palette, the lists, the
  questions, the README, the colour and line type pickers) is dark and a little transparent like the side panels,
  with light text, light text boxes and buttons in the accent colour, instead of a white window.
- **Lists on the dark windows are light**: the drop-down of a choice box (the type of a new property, the forms of
  the palette), the chosen value in the box, the lists of dialogs (systems, storeys, layers, language, drawings), the
  list of IFC classes and the texts of the colour and line type pickers draw their text light themselves. They took
  it from the light theme of the app and came out dark on dark.

### Local API and library

- `get` of a product says where it stands: `placement: {origin, angle}`.
- `summary`: the model in short for an agent (storeys with their elements by class, systems, the findings of
  `mep_check` and `model_check` by code, the file); every reply says its size (`bytes`), and a reply to HTTP or
  Intent larger than 256 KB comes in pages (`truncated`, `next`; `max_reply_bytes` changes the limit).
- Lengths may be written with their unit: `"1800 мм"`, `"180 cm"`, `"1,8 м"`, `"1.8m"`; replies stay in metres.
- A second token, only for reading, in the settings of the API: with it nothing can be changed (edits only as
  `dry_run`), files can be fetched but not uploaded or deleted.
- New operations `model_check`, `penetrations`, `penetration_table`, `palette_add`; the action `add_penetrations`;
  `add_door` takes `kind`; `check: ["model_check"]` of an edit answers the findings it brought.
- **Values of the standard property sets** (`Pset_*`, `Qto_*` in any case, so also Revit's `PSet_Revit_*`) are
  changed and removed by the core itself: the library refuses every change of such a set without its template
  catalog, which the app does not contain. A value is written in place, or as a copy for this set when the exporter
  wrote one property entity for several sets (Revit does); the type of the value stays the file's. A new property in
  a standard set, a set shared by several elements and the last property of a set are refused with the reason.
  `set_prop_batch`, and with it the translation of the texts of a model, takes the same way.
- `set_prop` writes `IfcPositiveInteger` and `IfcTimeStamp` as whole numbers and `IfcDescriptiveMeasure` as text,
  and refuses `IfcCompoundPlaneAngleMeasure`, `IfcComplexNumber` and `IfcBinary` with a clear message (they were
  written as text or refused as "not a number" before).

## 1.3.2

### IFC models

- **Palette of ready elements** in the 3D viewer: 61 buttons with pictures in 8 sections (building, heating and
  cooling, ventilation, water, sewer, sanitary, electric, furniture). A tap on the model places the element; equipment
  comes with its ports.
- **Routes of pipes and ducts** by taps: the route is laid out with bends (pipes round, ducts rectangular), starts and
  ends at free ports, and joins the system of its ports.
- **Ports, connections and systems**: connect and disconnect ports, make a system and add elements to it; "Show
  network" highlights what is connected to the selected element, "Check networks" lists gaps, open ports and size
  mismatches.
- **Any element class of IFC4** can be added (a list with search), as a box or with one of the shapes of the core.
- **New 3D model (IFC)** from scratch on the main screen: name, number of storeys and storey height. The empty model
  opens in the viewer and its first element comes from Edit (the edit buttons were off while the model had no
  geometry; fixed).

### Local API and library

- New operations: `new_ifc`, `palette`, `classes`, `ports`, `trace`, `systems`, `storeys`, `mep_check`; new edit
  actions `add_element`, `add_type`, `add_preset`, `add_run`, `add_port`, `connect`, `disconnect`, `add_system`,
  `assign_system`, `unassign_system`. Creating is for IFC4 and IFC4X3; an IFC2X3 model is read only.
- The core as a Rust library (`default-features = false`): only `acadrust`, `openbim-ifc` and `jni` are pinned to an
  exact version; the other dependencies are lower bounds, so a program that uses the library can update them. The app
  build stays exact through `Cargo.lock`.
- CI writes the results of every run to the branch `ci-evidence` (`git fetch origin ci-evidence`).
- Details: [docs/API.md](docs/API.md).

### Known limits

- Moving equipment does not yet move the pipes connected to it ("Check networks" shows the gap); a tee in the middle of
  a route, the preview of a route before it is written and the size of standard `Pset_*` properties come later (sizes
  are in the own set `SKT_Mep`).
- A new element in a model from SIKKATU does not go back into the SIKKATU project.

## 1.3.1

### Drawings (DXF / DWG)

- **Colour and linetype** of the selected object (and of a layer) are chosen from a colour palette and from a list of
  linetypes with a sample line each; both are drawn on the canvas, so a change is seen at once. The colours a DWG
  carries itself are shown, in a shade that stays readable on the canvas. A standard linetype that the drawing does not
  have yet (DASHED, HIDDEN, CENTER, PHANTOM, DOT, DASHDOT, DIVIDE, BORDER and their sizes) is added to it when picked.
- **Line weights** are drawn (button "Line weights" in the View panel, on by default).
- **Move by finger**: drag the selected object (a ghost shows where it goes, snapping works), or tap the start and the
  end; "Numbers" keeps the exact input and "Cancel" leaves the mode.
- **Scale corner**: what one and two cells of the grid are in mm, cm or m. A button at the top left shows or hides it;
  the choice is remembered. The grid now follows the zoom (a round step, anchored at the origin of the drawing).
- **Measuring**: the numbers of distance, angle and area were shown as 0.00; fixed. The buttons of the lower row are no
  longer cut off. The automatic dimension label says "Height".

### IFC models

- **Viewer panels**: Files (open a file, recent files; a drawing opens on the main screen), Settings and Texts.
- **Texts of an IFC model** can be extracted, translated and applied (names, descriptions, text values of single
  properties); a copy with the translation can be saved; the edit can be undone.
- **Move by finger**: carry an element over the horizontal plane through its centre, or tap where it should stand; the
  shift in metres is shown live. The scale corner works in 3D too (at the orbit target).
- **The view and the selection stay after an edit** (they were reset after every edit); after "Copy" the copy is
  selected. A wall that is deleted leaves its windows and doors in place, and the message says how many.
- **Switching to another app and back** (the taskbar icon of the app included) keeps the model with its unsaved edits,
  the camera, the selected element and the section. If the system unloads the whole app from memory, the model is read
  from the file again and the screen says that the unsaved edits are lost.
- The "agent view" dialog can show the view the way the screen sees the model.

### Interface

- The language chosen in Settings applies to all screens (the 3D viewer, the Inbox and the API screen too); messages of
  the core are shown in Russian and Chinese (the most frequent ones with exact wording).
- The README in the app is made from `README.md`, `README.ru.md` and `README.zh.md`; the Inbox and the API screen have a
  header with "Back".

### Local API and library

- New: the operation `linetypes`; the key `lt` of every primitive of the scene; `lineweights` of `view`; `extract_texts`
  and `apply_texts` for IFC; `orphaned_fillings` in the reply of `delete`. `set_linetype`, `add_layer` and
  `set_layer_props` add a standard linetype to the drawing when it is named.
- Fixed: `measure_points` was unknown through the session entry of the library.
- Details: [docs/API.md](docs/API.md).

### Known limits

- Moving in 3D has no ghost, only the live shift; the scale corner in 3D takes the unit of the model for a metre and is
  exact only at the plane of the orbit target.
- After the app is started again by the launcher, a 3D view that was opened by "show" with highlight or isolate comes
  back with the whole model.
- The 3D viewer still works on a copy and does not watch the file on disk; most messages of the core have a translation
  only by their code word.
- The yellow automatic dimension label can overlap its neighbours; the 3D viewer may close after returning from the list
  of recent files (cause not found).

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
