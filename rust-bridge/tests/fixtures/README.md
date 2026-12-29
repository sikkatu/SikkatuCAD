# Test files

Small files the tests of `rust-bridge/tests` read as they are (the large samples are fetched by
`tests/data/fetch_samples.py`). DXF files keep their CRLF line ends: `.gitattributes` treats them as binary.

| File | Source | Used by |
| --- | --- | --- |
| `draw_tool.json` | the shapes the live drawing tool of the app makes (written by `DrawToolTest.kt`) | `draw_ops.rs` |
| `fonts/HanTest-Regular.otf` | made by `fonts/make_font.py`: the letters 厨 and 房 of plain bars, outlines of CFF as in the Chinese font of Android; the computers of CI have no font with Chinese | `plot.rs` |
| `nul-in-group-code.dxf` | made by hand (126 bytes): a DXF whose group code line holds a NUL byte | `release_135.rs` (А2) |
| `rebar.ifc` | made by a script for these tests: a slab, a wall, a beam, a column and a footing with bars and a mesh of reinforcement, those of the slab and the wall as their parts, and a grid of five axes | `ifc_rebar.rs`, `ifc_reading.rs`, `plan_sheet.rs`, `ViewerScreenTest.kt`, `ViewerLookTest.kt` |
| `sikkatu-house-b.ifc` | Sikkatu `main` `ab8b066`: `sikkatu export --only ifc` of `tests/fixtures/house-b` (a house on a raft and piles, walls stopped at the faces of its columns) | `take_over_walls.rs`, `release_135.rs` (А3, Б5) |
| `sikkatu-house-b.loads.json` | made for the tests in the format of Sikkatu `schema/loads.schema.json` (`sikkatu-loads` 1), for the model above: every load goes to what is nearest under it, all piles carry the same; no calculation of a house | `loads.rs`, `LoadsScreenTest.kt` |
| `sikkatu-house-b.results.json` | made for the tests in the format of Sikkatu `schema/model-results.schema.json` (`sikkatu-model-results` 1), for the same model and the loads above: every beam bends as one that is held at both ends, every slab as a cushion, columns 300 mm wide hold them; no calculation of a house | `results.rs`, `ResultsScreenTest.kt` |
| `sikkatu-release-1.ifc`, `sikkatu-release-2.ifc` | Sikkatu `main` `e0fdf11`: `export.all` of the house of `tests/fixtures/house-b` before and after `arch.move_wall` of `wal-15` by 200 mm | `compare.rs` |
| `sikkatu-p01.dxf` | Sikkatu `tests/sketch/p01.dxf`: two storeys, labels with XDATA, doors, windows, a stair | `release_135.rs` (А4, Б1) |
| `sikkatu-p02.dxf` | Sikkatu `tests/sketch/p02.dxf`: a sketch "of another program", doors and windows in the gap between rooms | `release_135.rs` (Б1) |
| `sikkatu-p03.dxf`, `sikkatu-p04.dxf`, `sikkatu-p05.dxf` | Sikkatu `tests/sketch/p03.dxf`-`p05.dxf` (`main` `f7ac4c4`): an L-shaped house in Mexican Spanish; p01 with sides 600 mm apart (two overlaps); p01 with a short stair | `sketch.rs` (the codes of Sikkatu) |
| `sikkatu-s01.dxf` ... `sikkatu-s10.dxf` | Sikkatu `tests/sketch/s01.dxf`-`s10.dxf` (`main` `f7ac4c4`, s07-s10 of its PR 3.13): s01 a one-storey house; s02-s06 one finding each; s07 drawn by hand (a click near the first point, a bay as an arc, `\U+` escapes, an area line); s08 objects not read; s09 metres in a drawing of millimetres; s10 metres of UTM | `sketch.rs` (the codes of Sikkatu), `src/sketch.rs` (s07) |
| `sikkatu-variants.dxf` | `runs/plan-ccabff890268/variants.dxf` of Sikkatu `main` `5d15fbc`: `plan.generate --variants 2` for the brief of the sketch p01, a sheet with two variants of a house of two storeys | `SketchScreenTest.kt` (the answer to a sheet) |
| `sikkatu-s-dxf-probe.dxf` | Sikkatu `spikes/dxf/out/probe.dxf` (commit `a3e555a`): the S-DXF probe, a sheet A3 with a viewport at 1:50 | `layouts.rs` |
| `stair-turns-one-body.ifc` | made for the tests: the L stair of our own preset (16 risers, two flights and a landing), its two bodies united into one, as other programs write it | `lay_rebar.rs` |
| `title-block.dxf` | made with ezdxf for these tests: the title block of an office that does not exist, 185 by 55 mm, a block with nine attributes | `sheets.rs`, `SheetsScreenTest.kt` |

The files of Sikkatu are AGPL-3.0-or-later (github.com/sikkatu/SIKKATU), the same owner as SikkatuCAD.
