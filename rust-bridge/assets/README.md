# Assets of the native library

The fonts of the drawing texts (`src/font.rs`):

- `DejaVuSans.ttf` — DejaVu Sans 2.37 (Latin, Greek, Cyrillic, Armenian, Georgian, Hebrew, Arabic, Lao, signs) without
  hinting; the layout tables stay, for kerning, marks and Arabic joining. The licence is in `LICENSE-DejaVu.txt`; the
  family name stays "DejaVu Sans".
- `NotoSansThai-Regular.ttf` — Noto Sans Thai 2.002, unhinted (the build of the Noto project). SIL Open Font License
  1.1, in `LICENSE-NotoSansThai.txt`.

Other scripts (Chinese, Japanese, Korean, the scripts of India and the rest) come from the fonts of the device, found
by the script of a letter when one is met; they are too big to build in.

```
pyftsubset DejaVuSans.ttf --unicodes='*' --glyphs='*' --layout-features='*' --no-hinting --desubroutinize \
  --drop-tables+=DSIG,hdmx,VDMX,LTSH,PCLT,gasp,prep,fpgm,cvt,kern --name-IDs='*' --notdef-outline --output-file=DejaVuSans.ttf
```

`palette.json` (stage C10) is the palette of ready elements: sections, and in each the elements with their IFC class,
`PredefinedType`, geometry (boxes and cylinders in the element's own frame), ports, and the defaults of their forms.
It is built into the library (`include_str!`) and answered by the operation `palette`; the app draws a button for each
item with the picture `ic_p_<icon>.xml`. The unit test `the_palette_speaks_ifc4` checks every class, type and port
against IFC4, and `tests/palette_icons.rs` checks that every item has its picture.

`sheets/gost-r-21.101-2026.json` is the layout of the sheets: papers, frame, thicknesses of lines, the title blocks of forms 3 to
6 with the number of each graph, the tables of forms 1 and 2, and their words in the five languages of the app. Everything is in millimetres of
the paper, from the lower left corner of the form. It is written so that SIKKATU can read the same file. The
sizes are facts of the standard; no text or picture of it is copied. `src/sheet/form.rs` reads it.
