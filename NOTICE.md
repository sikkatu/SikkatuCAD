# Third-party notices

SikkatuCAD bundles the following third-party components:

## acadrust (MPL-2.0)

AcadRust is a DWG/DXF CAD engine, used unmodified as a library.
License: Mozilla Public License 2.0
The MPL-2.0 applies to the files of acadrust itself. This application's own
source files are licensed under AGPL-3.0-or-later (see `LICENSE`). MPL-2.0
allows combining acadrust with AGPL-3.0 code; acadrust is not modified here
and its source is available on crates.io (crate `acadrust`, version 0.6.9).

The DWG reader and writer of acadrust include code ported from ACadSharp:

> MIT License
>
> Copyright (c) 2021 Albert Domenech
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
> documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
> rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
> persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
> Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
> WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
> COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
> OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## AndroidX / Material Components (Apache-2.0)

Google Android support libraries and Material Design components.
License: Apache License 2.0

## serde_json (MIT OR Apache-2.0)

JSON serialization for the Rust-Kotlin bridge API.
License: MIT OR Apache-2.0

## jni (MIT OR Apache-2.0)

Java Native Interface bindings for the Android bridge.
License: MIT/Apache-2.0

Other Rust crates: Apache-2.0, 0BSD, BSD-2-Clause, BSD-3-Clause, BSL-1.0, LGPL-2.1-or-later (only as an OR-alternative alongside MIT/Apache-2.0), MIT, Unicode-3.0, Unlicense, Zlib

## DejaVu Sans (Bitstream Vera licence, DejaVu changes in the public domain)

The texts of drawings on the screen and in the raster views are drawn with DejaVu Sans without hinting
(`rust-bridge/assets/DejaVuSans.ttf`, 575 KB: Latin, Greek, Cyrillic, Armenian, Georgian, Hebrew, Arabic, Lao and
signs). The family name of the copy is still "DejaVu Sans"; it carries neither "Bitstream" nor "Vera" in its name, as
the licence asks of a modified font. The licence text is in `rust-bridge/assets/LICENSE-DejaVu.txt` and is part of
this notice.

## Noto Sans Thai (SIL Open Font License 1.1)

Thai letters: `rust-bridge/assets/NotoSansThai-Regular.ttf` (21 KB, unhinted, as built by the Noto project),
Copyright 2022 The Noto Project Authors. The licence text is in `rust-bridge/assets/LICENSE-NotoSansThai.txt` and is
part of this notice. Letters of other scripts are drawn with the fonts of the device, which are not shipped.

## rustybuzz (MIT), unicode-script, unicode-properties, unicode-ccc, unicode-bidi-mirroring (MIT OR Apache-2.0)

Shaping of the drawing texts: Thai marks on their consonant, Arabic joining, Indic clusters, kerning.

## earcutr (ISC), ttf-parser (MIT OR Apache-2.0)

Triangulation of hatch regions and glyph outlines, and the reader of the embedded font. `itertools` (MIT OR Apache-2.0)
comes with `earcutr`.

## i_overlay (MIT OR Apache-2.0), i_float, i_shape, i_tree, i_key_sort (MIT)

Boolean operations on polygons in whole millimetres: the rooms found from the walls of a storey (stage C14). The
same crate and version as SIKKATU (9.2.1). The core already carried an older i_overlay (4.5.2) through the geometry
of openbim.rs; the two versions are separate crates in the build.

## Artwork

The application icon, the splash image and the cone logo are original works of the copyright holder
(Sikkatu). They are distributed under the same licence as the rest of this repository
(AGPL-3.0-or-later). The licence grants no trademark rights; see "Trademarks" below.

## Rust crates linked into libcadbridge.so

The native library is built from crates.io sources pinned in `rust-bridge/Cargo.lock`
(153 crates in the Android build graph).

- Many crates of the openbim.rs and axiolid families are offered under
  `MPL-2.0 OR LicenseRef-Commercial` or `AGPL-3.0-or-later OR LicenseRef-Commercial`.
  This application uses them under the free alternative (MPL-2.0 or AGPL-3.0-or-later).
- `ifc-template-catalog` (buildingSMART property-set data under CC-BY-ND-4.0) is listed in
  `Cargo.lock` only because `openbim-ifc` declares it as an optional dependency. The features that
  enable it are not used: the crate is not compiled and none of its data is in the APK.
- `tools/check_licenses.py` (run in CI) fails if any crate in the Android build graph has no free
  licence alternative.

## Trademarks

The names "Sikkatu" and "SikkatuCAD" and the cone logo are trademarks of the copyright holder.
The AGPL-3.0-or-later license does not grant any right to use them (AGPL-3.0, section 7(e)).
Modified versions must use a different name and logo.

## License history

Versions up to and including 1.0.3 were published under the previous source-available license.
Copies already obtained under that license remain governed by it. Later versions are licensed under AGPL-3.0-or-later.
