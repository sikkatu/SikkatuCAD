# Assets of the native library

`DejaVuSans-subset.ttf` is DejaVu Sans 2.37 cut down with `fonttools` (`pyftsubset`) to what a drawing needs:
Latin (U+0020-007E, U+00A0-00FF), Cyrillic (U+0401-045F, U+0490-0491), dashes and quotes, bullet, ellipsis,
U+2116 (numero), U+2212 (minus), U+2205, U+2300 and U+25A1; no hinting, no layout tables. The licence is in
`LICENSE-DejaVu.txt`; the family name stays "DejaVu Sans".

```
pyftsubset DejaVuSans.ttf --unicodes="U+0020-007E,U+00A0-00FF,U+0401-045F,U+0490-0491,U+2013-2014,U+2018-201D,U+2022,U+2026,U+2116,U+2212,U+2205,U+2300,U+25A1" \
  --layout-features='' --no-hinting --desubroutinize --drop-tables+=GSUB,GPOS,GDEF,kern,DSIG,hdmx,VDMX,LTSH,PCLT,gasp,prep,fpgm,cvt \
  --output-file=DejaVuSans-subset.ttf
```

`palette.json` (stage C10) is the palette of ready elements: sections, and in each the elements with their IFC class,
`PredefinedType`, geometry (boxes and cylinders in the element's own frame), ports, and the defaults of their forms.
It is built into the library (`include_str!`) and answered by the operation `palette`; the app draws a button for each
item with the picture `ic_p_<icon>.xml`. The unit test `the_palette_speaks_ifc4` checks every class, type and port
against IFC4, and `tests/palette_icons.rs` checks that every item has its picture.
