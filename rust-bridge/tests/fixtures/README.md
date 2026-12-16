# Test files

Small files the tests of `rust-bridge/tests` read as they are (the large samples are fetched by
`tests/data/fetch_samples.py`). DXF files keep their CRLF line ends: `.gitattributes` treats them as binary.

| File | Source | Used by |
| --- | --- | --- |
| `draw_tool.json` | the shapes the live drawing tool of the app makes (written by `DrawToolTest.kt`) | `draw_ops.rs` |
| `nul-in-group-code.dxf` | made by hand (126 bytes): a DXF whose group code line holds a NUL byte | `release_135.rs` (А2) |
| `sikkatu-house-b.ifc` | Sikkatu `main` `ab8b066`: `sikkatu export --only ifc` of `tests/fixtures/house-b` (a house on a raft and piles, walls stopped at the faces of its columns) | `take_over_walls.rs`, `release_135.rs` (А3, Б5) |
| `sikkatu-p01.dxf` | Sikkatu `tests/sketch/p01.dxf`: two storeys, labels with XDATA, doors, windows, a stair | `release_135.rs` (А4, Б1) |
| `sikkatu-p02.dxf` | Sikkatu `tests/sketch/p02.dxf`: a sketch "of another program", doors and windows in the gap between rooms | `release_135.rs` (Б1) |
| `sikkatu-s-dxf-probe.dxf` | Sikkatu `spikes/dxf/out/probe.dxf` (commit `a3e555a`): the S-DXF probe, a sheet A3 with a viewport at 1:50 | `layouts.rs` |

The files of Sikkatu are AGPL-3.0-or-later (github.com/sikkatu/SIKKATU), the same owner as SikkatuCAD.
