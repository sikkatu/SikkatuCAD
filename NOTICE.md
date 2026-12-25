# Third-party notices

SikkatuCAD bundles the following third-party components:

## acadrust (MPL-2.0)

AcadRust is a DWG/DXF CAD engine, used unmodified as a library (crate `acadrust`, version 0.6.9 on crates.io).
License: Mozilla Public License 2.0

Two files of this application are taken from acadrust 0.6.9 and changed: `rust-bridge/src/acis/tess.rs` and
`rust-bridge/src/acis/scene.rs`, which turn the bodies of a drawing into triangles. They stay under the MPL-2.0; what was
changed is said at the head of each. The MPL-2.0 applies to these files and to the library. All other source files of this
application are licensed under AGPL-3.0-or-later (see `LICENSE`); the MPL-2.0 allows them to be combined.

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

## hayro-interpret and its parts (MIT OR Apache-2.0)

Reads the pages of PDF files (crates `hayro-interpret`, `hayro-syntax`, `hayro-font`, `hayro-cmap` and others of the
hayro project), with `kurbo` for curves and `skrifa` for letters.
License: MIT OR Apache-2.0

They carry the fonts that a PDF may ask for without holding them, which come from PDFium:

> Copyright 2014 PDFium Authors. All rights reserved.
>
> Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
> following conditions are met:
>
> * Redistributions of source code must retain the above copyright notice, this list of conditions and the following
> disclaimer.
>
> * Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
> disclaimer in the documentation and/or other materials provided with the distribution.
>
> * Neither the name of Google Inc. nor the names of its contributors may be used to endorse or promote products
> derived from this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
> INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
> DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
> SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
> SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
> WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
> OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

and the character maps of Adobe for Chinese, Japanese and Korean letters:

> Copyright 1990-2023 Adobe. All rights reserved.
>
> Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
> following conditions are met:
>
> Redistributions of source code must retain the above copyright notice, this list of conditions and the following
> disclaimer.
>
> Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
> disclaimer in the documentation and/or other materials provided with the distribution.
>
> Neither the name of Adobe nor the names of its contributors may be used to endorse or promote products derived from
> this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
> INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
> DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
> SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
> SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
> WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
> OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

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

## rustybuzz (MIT), unicode-script, unicode-properties, unicode-ccc, unicode-bidi, unicode-bidi-mirroring (MIT OR Apache-2.0)

Shaping of the drawing texts: Thai marks on their consonant, Arabic joining, Indic clusters, kerning, and which way each
part of a line runs.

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
