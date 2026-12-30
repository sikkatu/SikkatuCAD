# Development notes

Runtime findings, sizes, and timings recorded while working under the Studio
spec. Newest entries on top.

## 2026-12-08 — T15c: new drawing is a file, icons and tooltips, live drawing, README and captions
- New drawing did not exist anywhere: "New drawing" only opened an in-memory core session (`new_dxf`); no file was
written and nothing was put into the recent list, so there was nothing to find after leaving it. Now it writes a real
`Drawings/<name>.dxf` into the managed storage (`FileLibraryStore.newDrawingFile`, `registerDrawing`), shows up under
Files / Recent, and saves itself after every edit (`autosaveOwnDrawing`: `save_as_dxf` over the same file; a failed
save keeps `dirty` and says so in the status line). An empty own drawing that is opened again shows a blank sheet
(`blankSheet`) instead of the "no entities" card. "Clear history" keeps the own drawings. "Save as DXF/DWG" is still a
copy exported through the system picker. Locked on the core side by `draw_ops.rs::a_new_drawing_is_a_file_that_keeps_its_changes`.
- Buttons: no "…" at the end of a label (84 labels), a small drawing in front of every button (`ButtonGlyphs`: one table
label -> icon + tooltip; 67 vector icons `ic_*`), a tooltip on hover and on long press (`TooltipCompat`, minSdk 24),
also for the bottom navigation and the buttons of the IFC viewer. `ResourceStringsTest` checks every resource of the
table exists, every tooltip is in en/ru/zh and no button label ends in dots.
- Live drawing replaces the number forms of the add buttons: a finger drags a shape on the sheet and it follows the
finger (dashed, with a live length/angle/radius label and snapping to the points of the drawing), lift the finger to
put a point, drag a placed point to move it, two fingers still zoom and move the sheet; the person confirms with Add (or
cancels), then the shape is one `add` request (one undo step). A small card in the top right corner (`DrawPanel`)
shows the numbers of the shape live and takes typed values for exact geometry (typing into an empty shape makes one at
the middle of the visible sheet). The logic is `DrawTool` (pure Kotlin, `DrawToolTest`, 12 tests); the shared fixture
`rust-bridge/tests/fixtures/draw_tool.json` holds what each shape must send, and `draw_ops.rs::the_shapes_of_the_live_drawing_are_what_the_core_adds`
checks the core accepts and draws exactly those. An edit no longer resets zoom and move (`DxfCanvasView.setDocument(doc, keepView = true)`).
- README showed one solid paragraph with `##` and `-` visible. Cause: the Android resource compiler folds every raw
line break inside a `<string>` into a space (only `\n` stays a line break). Fixed by spelling them `\n` in
`ui_readme_full`, `fps_result` and `ui_dwg_warn`. `ResourceStringsTest` compiles the strings the way aapt2 does.
- UI: the groups of buttons have no captions or hints (`SideColumn.newGroup()` starts a framed group); the IFC viewer
keeps Fit, All, Agent view, FPS test and Edit in the bottom bar; the stale "Import local maps" button is gone;
repeated headings, the About card, "Files by type" and the empty-state texts are gone.
- Not verified: there was no Gradle build and no run on a device. `CadUi`, `ButtonGlyphs`, `DrawTool`, `DrawPanel`
type-check against Android stubs; `MainActivity`, `Viewer3dActivity` and `DxfCanvasView` are reviewed by hand only.

## 2026-12-08 — T15b: fixes on PR #21 (new drawing, dialog fields, button look)
- Bug: "new drawing" failed with `Value 200 of type java.lang.Integer cannot be converted to JSONObject`.
Cause: the global `cb_api_call` answers `"<HTTP status> <JSON envelope>"` (not JSON as a whole); `newDrawing`
parsed it as JSON. Fix: `ApiReply` (splits with `ApiRouter.splitStatus`, throws with the error code on
non-200). Locked by `rust-bridge/tests/draw_ops.rs::a_new_drawing_through_the_c_abi_as_the_app_makes_it`
(the C ABI exactly as the app calls it) and by `ApiReplyTest`.
- Bug: dialog fields kept their old value, typing "NEW" gave "0NEW". Fix: every `EditForm` text field selects
all on focus (`setSelectAllOnFocus` + a focus listener) and `FormDialog` focuses the first field when shown.
- UI: buttons are small coloured ovals with a visible edge (never white, white is for inputs), grouped by
function in framed groups and flowing side by side (`CadUi`, `FlowLayout`, `SideColumn`). The IFC edit tools are
a side panel opened from a bottom-bar button, like the DXF/DWG one. The object panel shows colours,
lineweights and GUIDs as text (`ObjectText`), geometry fields have light text in the dark panel,
View Readme renders headings, bullets, bold and links (`MiniMarkdown`).
- Checked: Rust tests, JVM tests of `ApiReply`, `ObjectText`, `MiniMarkdown`; the UI classes type-check against
Android stubs only. A Gradle build and a tablet pass are still needed.

## 2026-11-28 — Phase 2 review items 1,2,3,5,9: SrcMeta/EmitCtx refactor + new tests
Commits since item 6/4:
- 4c45def (items 1,2,3,5): `to_wcs()` (arbitrary axis) wired into CIRCLE/ARC
center, POINT location, TEXT/MTEXT insertion, Solid for corners; LwPolyline
points through `ocs_points_to_wcs()`. `SrcMeta` captured BEFORE explode
(`inherit_common()` nulls handle) and threaded through emit/prim_for;
`combine_handle` joins '<INSERT>/<CHILD>' chains; `EmitCtx.admit()` enforces
the 2,000,000 prim cap at every emission (recursive walks cannot bypass),
`enter_block`/`leave_block` catch cycles as `CYCLE::<block>` in unsupported.
- e1467c2 (item 2 tail): per-child SrcMeta for block children using `i % n_block`
so MINSERT arrays stay deterministic.
- 80a0afd (item 9): tests/scene_wcs.rs (4), tests/scene_insert.rs (3, incl.
build_scene_limited cap test + self-referencing block CYCLE case).
- 2d4791d, 392c6a1 (items 7,8): CI fetch_samples.py with SHA-256 hard-fail
before `cargo test`; mep_histogram became real regression test (asserts
unsupported == {OLE2FRAME: 2} on 4 Sonsbeek DWGs; INSERT count stays 48,
DIMENSION 16 per spec 5.4); no more silent fixture skips in tests/scene.rs.
- a287fe7 (item 12): tests/scene_color.rs (ByLayer resolution, ACI/RGB passthrough,
ByBlock/None fallback to white, missing layer fallback).
- bcf3ccc (items 13,14): tests/scene_meta.rs (bounds from prims vs declared_bounds
from header; counts are source entity counts not prim counts);
declared_bounds returns None on the default sentinels.
- 5f2aa72 (item 16): pin dependency versions exactly (acadrust =0.5.5, serde_json =1.0.151,
jni =0.21.1).
- 0222ca6 (items 9,11): tests/scene_dimension.rs (DIMENSION block-first order,
all descendants share dimension handle even for the explode fallback).
- d568d43 (item 9 curves): tests/scene_curves.rs (ELLIPSE/bulge sampling on the
true analytic curve, SPLINE unbroken POLY); new `spline_poly_prim()` evaluates
the real NURBS via de Boor (weights through homogeneous coords) instead of
acadrust explode_spline (which loses the curve).
WCS semantics confirmed from acadrust 0.5.5 source: `transform_*` keep entity
coords in the local OCS of each entity's `normal`, so a one-shot `to_wcs`
in `elementary_prims` is safe for both top-level entities and exploded
INSERT descendants (no double transform). `transform_line`/`transform_point`
do NOT re-derive an OCS; the reader stores OCS coordinates + normal directly.
Test count after this round: 25 Rust tests green (cargo test --release 13 suites).
— Remaining work before Phase 2 sign-off: golden tests vs old Kotlin parser (item 10), 
Part 5 API surface (items 17-21: cb_call/cb_call_bytes + api.rs + JNI + CadBridge.kt + SceneLoader.kt + Kotlin data classes),
and final Part 6 report.

## 2026-11-26 — Phase 2 review item 6: ELLIPSE/INSERT in unsupported FIXED

Root causes (diagnosed on `SONSBEEK-BG Water+Gas+CV.dwg`):
- `INSERT:32` — the 16 DIMENSION anonymous blocks (*D*, *D0..*D14) each
  contain 2 nested INSERTs (arrow-head circles referencing block
  "ALL_ML_KREIS"). `emit_walk_dim` had no Insert branch, so those fell into
  the generic `e.explode()` fallback which returns an empty Vec for Insert
  (atomic per acadrust's explode() doc) -> counted `unsupported: INSERT`.
  FIX: explicit `EntityType::Insert` branch in `emit_walk_dim` that expands
  via `Insert::explode(&block_entities)` and recurses, stamping every
  descendant prim with the DIMENSION's handle per spec 5.1.
- `ELLIPSE:40` — small marker circles (block "NSY101", r=0.15 scaled 0.2x =
  0.03m; 33 model-space CIRCLEs hit the same path via *D* arrow circles).
  `Insert::explode` -> `explode_single` converts CIRCLE -> ELLIPSE and the
  resulting `major_axis_length` (~5e-11) trips `explode_ellipse()`'s
  `a < 1e-10` guard -> empty Vec -> unsupported.
  FIX: new `ellipse_poly_prim()` in scene_emit.rs emitting a POLY
  approximation (<=5 deg step) directly; wired into `prim_for()` before any
  explode() call so degenerate ellipses never reach the bail-out.

After the fix, `mep_histogram` unsupported maps are exactly `{OLE2FRAME: 2}`
for all four Sonsbeek MEP DWGs, matching spec section 5.4 ("единственная
нерисуемая сущность — Ole2Frame"). Primitive counts rose correspondingly
(6505 -> 6641 etc.: minus 32 empty INSERT + 40 degenerate ELLIPSE losses,
plus the newly emitted arrow-head/marker geometry).

Also: `normalize`/`cross` in scene.rs made `pub(crate)` for reuse by
scene_emit.rs. Diagnostic script `tests/diag_explode.rs` removed after
root-causing (kept out of the repo per "не рефакторить то, чего в ТЗ нет").

## 2026-11-26 — Phase 2 scene build: mep_histogram on real DWG fixtures

- `cargo test --test mep_histogram -- --nocapture` over the owner-provided
  `rust-bridge/tests/data/mep_dwg/*.dwg` + `roundtrip/*.dwg` (4 + 3 files):
  - `SONSBEEK-BG Water+Gas+CV.dwg`: prims=6505, counts
    {LINE:6093, LWPOLYLINE:84, HATCH:22, INSERT:48, DIMENSION:16, MTEXT:39,
    ARC:40, CIRCLE:33, OLE2FRAME:2}, unsupported
    {OLE2FRAME:2, INSERT:32, ELLIPSE:40} — matches the fixture README's
    entity inventory exactly (Line 6093, LwPolyline 84, Hatch 22, Insert 48,
    Dimension 16, MText 39, Ole2Frame 2).
  - `SONSBEEK-V1 Sparingen.dwg`: prims=478, counts {LINE:176, INSERT:48,
    ARC:40, DIMENSION:16, MTEXT:31, OLE2FRAME:2, HATCH:22, CIRCLE:15} — the
    "линий 176" from the README.
  - `example_2000.dwg` / `example_2018.dwg` (roundtrip suite, R2000/R2018):
    prims=575 each, rich feature mix (SPLINE 2, POLYFACEMESH 1, MLINE 1,
    SOLID 1, DIMENSION 10, ATTDEF 2, RAY, XLINE, TABLE, TOLERANCE…).
    Unsupported yet: `3DSOLID:1, REGION:2` (ACIS/B-rep meshing pending 5.6)
    `WIPEOUT:2, ATTDEF:2, LIGHT:1, RAY:1, XLINE:1, TABLE:1, TOLERANCE:1`.
  - `Point.dwg` (minimal): prims=1, {POINT:1}, no unsupported.
- Resolved in a follow-up commit within this phase (see "Phase 2 review
  item 6" entry above): `ELLIPSE:40` and `INSERT:32` now convert to real
  scene primitives instead of landing in `unsupported`. The only remaining
  unsupported content on MEP DWGs is OLE2FRAME (intentional per spec 5.4).
- ACIS tessellation for 3DSOLID/REGION is explicitly deferred to 5.6
  (SolidMesher trait + NoMesher), matching the spec.

## 2026-11-25 — Phase 0 (build and baseline)

- CI run #14 (id 45543970022, commit cece20f0, branch studio) is green: host
  `cargo test --release` (1 passed), `cargo ndk` cross-build,
  `./gradlew :app:assembleDebug`. The built APK contains
  `lib/arm64-v8a/libcadbridge.so` (5 615 944 bytes) produced in the same
  run. CI toolchain is rustc 1.100.0 (>= 1.99 as required).
- Host `rustc` in the development sandbox is 1.98.1, so `cargo test` was run
  locally with `--ignore-rust-version` (the crate now declares
  `rust-version = "1.99"` per spec). CI toolchain confirmed at 1.100.0.
- `rust-bridge/examples/` no longer compiles against acadrust 0.5.5:
  `probe_star.rs` references `Dimension` fields that were renamed
  (`insertion_point`, `definition_point`, `text_middle_point`). These are
  one-shot development probes from the original project and are deleted in
  phase 1A; autodiscovery of examples is disabled in Cargo.toml
  (`autoexamples = false`) until then, so `cargo test --release` runs the
  lib and integration tests only. `cbtest.rs` / `e2e_translate.rs` compile
  and are migrated to `tests/legacy_text.rs` in phase 1A.
- `libcadbridge.so` committed to git was 5 619 712 bytes (5.6 MB). It is now
  removed from the repository and built by CI via `cargo ndk`.

## ACIS bbox (fix A6): ограничение

Габарит тела строится по вершинам SAT (записи `point`). Проверено на 3dsolids.dxf (4 бокса) и
example_2000.dwg (1 3DSOLID + 2 плоских REGION): ящики верные. Не проверено (в наборе нет таких тел):
у цилиндра/сферы/тора вершины лежат только на швах, поэтому ящик может получиться меньше тела
или вырожденным. Настоящее решение — SolidMesher (5.6), фаза 3. Сейчас не менять. (Сделано 2026-12-25, `src/acis/`.)

## Отклонение от спецификации 5.1: высота TEXT — ключ `ht` (fix H1)

В таблице типов ТЗ у TEXT поле `h` — это высота, а в общих полях `h` — handle
сущности. Ключи совпадали, и при слиянии JSON handle затирал высоту: на
устройстве Kotlin разбирал handle как число (`"1814"` → 1814 м, `"19E5"` →
1 900 000 м) и буквы закрывали весь вид. Решение: handle остаётся `h`,
высота текста передаётся как `ht` (число, единицы чертежа). `scene.rs::merge`
больше не перезаписывает ключи примитива, тест `scene_json_keys.rs` держит
формат. Потребителям JSON сцены (Kotlin SceneLoader, HTTP API, Studio):
читать высоту текста из `ht`, не из `h`.

## 2026-12-01 — Блок D: `.dxf` открывается через мост, Kotlin-парсер DXF удалён

- `DocumentParser.kt`: 1015 → ~250 строк. Осталось: выбор формата по расширению и
  содержимому, карточка версии DWG, `plainCadText`, сырой текст DXF для
  `DxfLosslessEditor`. Геометрию DWG и DXF читает Rust (`SceneLoader`), у DXF
  тоже есть живая сессия (`ParsedCadFile.Dxf.sessionId`), её берёт панель перевода.
- Мост: `cb_open` снимает UTF-8 BOM и перекодирует UTF-16 в UTF-8 (acadrust их не
  читает). Кодовые страницы `$DWGCODEPAGE` (ANSI_1251 и др.) acadrust читает сам.
- Исправлен Rust `plain_text`: однобуквенные команды (`\L \l \O \o \K \k \N`)
  снимались уже после удаления обратных слэшей и оставляли буквы в тексте.
  Теперь Rust и Kotlin (`plainCadText`) дают одинаковый результат, общая таблица —
  `tests/plain_text_parity.rs` (ожидаемые строки получены прогоном Kotlin на JVM).
- `DxfLosslessEditor` сравнивает `plainCadText(сырой текст)` с текстом сцены. Раньше
  любой MTEXT с `\P`/`\fArial;` или TEXT с `%%d` считался «изменённым», и
  «Экспорт DXF (только текст)» портил файл даже без правок.
- Не менялось: бинарный DXF отклоняется (s0502); у DXF R12 без кодов `5` handle
  синтетические, экспорт текста их не находит (файл остаётся как был); `\U+XXXX` в
  MTEXT не раскрывается; названия единиц теперь английские (как у DWG); DWG,
  который мост не принял, показывается карточкой версии (запасного разбора нет).

## 2026-12-01 — PR №3: проба openbim-ifc под Android

Итог: ПРОШЛА.

- Зависимость: openbim-ifc =0.42.0, default-features = false, фичи step, schema,
  properties, selector, author, spatial, validate, mesh, colour. Новых нативных
  зависимостей нет (ни *-sys, ни cc; из системных — только libc).
- CI-прогон: https://github.com/sikkatu/SikkatuCAD/actions/runs/46643921682 (2/3),
  baseline https://github.com/sikkatu/SikkatuCAD/actions/runs/46643509071 (1/3).
  Шаги `Build Rust bridge for Android` и `Link the IFC probe for Android` зелёные.
- libcadbridge.so: до 5922296 байт, после 5921512 байт. Различие мало, потому что код
  моста IFC ещё не вызывает (линкер выбрасывает неиспользуемое).
- ifc_probe под arm64 (release): 6013496 байт. Это оценка стоимости IFC в .so после фазы 3.
- Хост, AC20-FZK-Haus.ifc: products=121 meshes=107 empty=14 failures=0 triangles=22272
  (держит tests/ifc_probe_numbers.rs).
- Не проверено: запуск на планшете (скорость, память, потоки rayon) — фаза 3.

## 2026-12-02 — Фаза 3: IFC в ядре Rust (без изменений Kotlin)

- `Session.doc` теперь `enum Doc { Cad(CadDocument), Ifc(Box<IfcDoc>) }` (`lib.rs`).
  `cb_open` выбирает формат **по содержимому**, не по имени: `ISO-10303-21` в
  первых байтах — IFC; `AC` — DWG; остальное — DXF. `.ifcZIP` и `.ifcXML`
  отклоняются понятным сообщением (читаются только `.ifc` в формате STEP).
  `cb_source_format` отдаёт `"ifc"`.
- Весь код IFC — `src/ifc_doc.rs` (операции) и `src/glb.rs` (писатель glTF 2.0
  Binary без зависимостей, кроме `serde_json`). Чертёжные вызовы
  (`cb_extract_texts`, `cb_apply_texts`, `cb_save_dxf`, `cb_save_dwg`) на IFC-сессии
  возвращают `ERR:not a drawing`; IFC-операции на чертеже дают
  `not_supported_for_format`.
- Операции `cb_call` (только чтение; правки — фаза 6): `ping`, `info`, `tree`,
  `get{guid|id}`, `find{selector,limit?}`, `validate`, `mesh_report{detail?}`,
  `scene`, `save{path}`, `glb` (сводка; сами байты — `cb_call_bytes` с тем же запросом;
  `up:"y"` по умолчанию, `up:"z"`, `guids:[…]`). Коды ошибок: `no_session`,
  `bad_args`, `not_found`, `not_supported_for_format`, `io`, `internal`.
  `model_broken` из списка 8.4 верховного ТЗ используется только как значение
  `verdict` в `mesh_report`; кодом ошибки операции он не возвращается.
- `mesh_report`: `verdict: "model_broken"`, если отказов больше 5 % от
  (ok + failed); `"suspect_units"`, если габариты по всем осям < 1 м или хотя бы по
  одной > 10 км. Список отказов всегда с GUID и причиной, причины сгруппированы
  (`failures_by_reason`, номера сущностей заменены).
- Инструмент для ручной проверки любого IFC (в том числе из SIKKATU), хост:
  `cd rust-bridge && cargo run --release --example ifc_inspect -- FILE.ifc`
  (info, проверка геометрии, validate), свои запросы —
  `… -- FILE.ifc '{"op":"find","selector":"IfcDoor"}'`, GLB для любого
  glTF-просмотрщика — `… -- FILE.ifc --glb OUT.glb [--up z]`.
- Числа, эталон `AC20-FZK-Haus.ifc` (держит `tests/ifc_ops.rs`): 121 продукт, 107
  с мешем, 14 без геометрии (IfcAnnotation), 0 отказов, 22 272 треугольника, габариты
  ≈ [−3, −3, −1] … [15, 13, 6.32] м; в GLB 107 узлов; `save` → повторное чтение:
  44 249 сущностей, те же классы и те же GlobalId.
- Время на хосте (контейнер разработки, opt-level 1, ориентир, не планшет): FZK —
  открытие ≈ 0,1 с, `mesh_report` ≈ 0,14 с, `validate` ≈ 0,19 с; Clinic_HVAC
  (456 тыс. сущностей, IFC2X3) — открытие ≈ 1 с, меши ≈ 3,7 с, `validate` ≈ 2,6 с.
- Известные границы:
  - **На планшете не запускалось.** Линковку под Android проверяет только CI;
    скорость и память (меши Clinic_HVAC — 539 тыс. треугольников — держатся в
    памяти после первого `mesh_report`/`scene`/`glb`) нужно измерить в фазе 4.
  - Вердикты считаются буквально по верховному ТЗ и на крошечных файлах дают
    «ложные тревоги»: `1269--Project_IfcDuctFitting` (1 из 3 продуктов не
    построился) → `model_broken`; `building_service_element_air-terminal`
    (0,6 × 0,6 × 0,7 м, единица — дюйм, пересчёт верный) → `suspect_units`.
    Вердикт — подсказка, полный список всегда рядом.
  - `unit_mix_office.ifc` (смесь единиц) в репозитории нет — его должен принести
    владелец/HarnessBIM; пока единицы проверены на мм (Building-*, Infra-*) и дюймах.
  - Фикстуры лежат в `tests/data/ref_ifc/` и `tests/data/mep_ifc/` (так их
    скачивает `fetch_samples.py`), а не в `tests/data/ifc/`, как в верховном ТЗ.
  - Чтение строгое (`StepCodec`): повреждённый STEP отклоняется целиком, без
    «лояльного» режима. `validate` показывает не более 500 ошибок и 500
    предупреждений (счётчики полные).
  - Индекс селектора строится заново на каждый `find`; свойства и количества
    считаются при первом `get` и кэшируются.
  - Вызовы моста идут под одним глобальным мьютексом сессий: долгий
    `mesh_report` большого файла задерживает остальные вызовы (чертёж в это время
    не отвечает). Вызывать из фонового потока.
  - Kotlin по-прежнему отвергает `.ifc` по расширению: просмотр и открытие в
    приложении — фаза 4.
- libcadbridge.so (arm64, release, CI): до фазы 3 — 5 921 512 байт, после — 14 436 168 байт; прогон https://github.com/sikkatu/SikkatuCAD/actions/runs/47004397366.

## 2026-12-03 — Фаза 4A: глаза агента в ядре Rust (растеризатор, `view`, `view_set`, `mesh_buffers`, `cadtool`)

- Что добавлено, всё в `rust-bridge` (Kotlin не тронут): `src/raster/` (камеры,
  отсечение, растеризатор на CPU, PNG-кодировщик и растровый шрифт), `src/render_scene.rs`
  (общая сцена для IFC и чертежей), `src/view.rs` (операции `view`, `view_set`,
  `mesh_buffers`), `src/bin/cadtool.rs` (командная строка, собирается только с
  `--features cli`), `tests/view_ops.rs` (14 тестов через C-ABI).
- Операции `cb_call` / `cb_call_bytes` (работают и на IFC, и на DXF/DWG; только то, что
  имеет смысл для формата, остальное — `not_supported_for_format`):
  - `view`: PNG + JSON + буфер id (по одному `u32` на пиксель; 0 = фон, иначе индекс в
    таблице `ids`). Камеры: пресеты `top front back left right iso_ne iso_nw iso_se iso_sw
    walk`, произвольная `{eye,target,fov,up}`, орбитальная `{azimuth,elevation,ortho}`.
    Сечение `{axis,at,keep}` с «шапкой» среза. Фильтры (`classes`, `selector`, `storey`,
    `hide_guids`, `isolate_guids`), подсветка с просвечиванием (`highlight`, `xray`),
    раскраска `color_by` (`class`, `storey`, `model`, `none`, `property:Pset.Name`),
    подписи `labels`, режим проёмов `openings`.
  - `view_set`: контактный лист — `overview` (3×3), `plans` (план каждого этажа на высоте
    1,2 м), `orbit` (кадры по кругу, `frames` 2..36, `wobble` — качание высоты камеры),
    `sections` (равномерные сечения по оси). Набор `diff` — фаза 6 (сейчас `bad_args`).
  - `mesh_buffers`: бинарный `SKMB` v1 для OpenGL-просмотрщика (фаза 4B).
  - Ответ `view` содержит `health` (для чертежа `null`) и, когда модель плохая, `verdict`
    (`model_broken`, `suspect_units`) плюс **плашку на самой картинке** («MODEL BROKEN», «CHECK UNITS»,
    «NO GEOMETRY»): тихой «красивой» картинки по сломанной модели не бывает.
- **Проёмы.** `mesh_report`/`scene`/`glb` отдают «грубую» геометрию (стена без окон).
  `view` и `mesh_buffers` по умолчанию строят **чистую** геометрию для хозяев
  `IfcRelVoidsElement` и кэшируют её; если построить не удалось — берётся грубая
  геометрия, и это видно в `openings.gross_fallback`. `openings:"ignore"` отключает.
  На FZK: 9 хозяев, 0 откатов, построение ≈ 0,18 с (один раз на сессию).
- Числа (хост разработки, opt-level 1, ориентир, **не планшет**): FZK, `view` 1024×768
  iso_ne ≈ 0,26 с (первый вызов, включая меши и чистую геометрию; открытие файла
  отдельно ≈ 0,1 с); Duplex_MEP — 3,3 с; Clinic_HVAC (539 тыс. треугольников) — 5,6 с
  (около 3,7 с из них — построение мешей, ≈ 1,9 с — растеризация). Цель «< 1 с» из
  верховного ТЗ выполняется для FZK и не выполняется для крупных моделей.
  На более быстрой машине ревьюера: открытие 1,2 с, view 3,1 с.
- Известные границы:
  - Растеризатор — CPU, плоская заливка, 4×4 «экранная дверь» для прозрачности,
    обводка по смене id/нормали. Это картинка «для глаз агента», не для людей.
  - **Орбита.** Виды с противоположных сторон прямоугольного дома почти одинаковы
    (на FZK отличаются на 0,9–1,6 % пикселей), поэтому требование «все пары кадров
    отличаются > 5 %» верховного ТЗ для 12 кадров по честному кругу невыполнимо;
    соседние кадры отличаются сильно. Параметр `wobble` (градусы) качает высоту камеры
    по `sin(az + 15°)`, и тогда все пары разные (тест `tests/view_ops.rs` проверяет обе
    формы).
  - Файл с далеко разбросанными мелкими элементами (`Building-Hvac.ifc`) даёт почти
    пустую картинку: камера охватывает весь габарит. Устойчивый габарит (без выбросов)
    не сделан; обход — `filter.isolate_guids`/`storey` или явная камера.
  - Для чертежей: подписи (`TEXT`) не рисуются; белый и почти белый цвета
    заменяются тёмно-серым; идентификатор элемента — хэндл DXF.
  - `unit_mix_office.ifc` (смесь единиц) по-прежнему отсутствует — баннер единиц
    проверен на `building_service_element_air-terminal.ifc`, баннер сломанной модели —
    на `1269--Project_IfcDuctFitting.ifc`.
  - Размер `libcadbridge.so` на Android: 14 705 928 байт (до фазы 4A: 14 436 168,
    прирост +269 760); `ifc_probe` — 6 013 496 байт, без изменений (CI 47077557270).
    OpenGL-просмотрщик не делался (фаза 4B). На планшете ничего не запускалось.
  - `miniz_oxide` уже был в `Cargo.lock` (через `acadrust` → `flate2`); в нём
    изменилась одна строка — зависимость `cadbridge`.
- Инструмент проверки глазами на хосте:
  `cd rust-bridge && cargo run --release --features cli --bin cadtool -- view FILE.ifc --preset iso_ne --out /tmp/a.png`
  (подробности — шапка `src/bin/cadtool.rs`). CI гоняет хост-тесты теперь с
  `--features cli`; Android-сборка без этой фичи бинарник не собирает.

## 2026-12-03 — Фаза 4B: 3D-просмотрщик IFC и чертежей (Kotlin + OpenGL ES 3.0)

- Что добавлено (только `app/`, Rust не тронут): `Viewer3dActivity` (экран), `GlSceneView`
  (`GLSurfaceView`, GLES 3.0), `Viewer3dLoader` (вызовы моста), `MeshModel` (разбор `SKMB` v1),
  `OrbitCamera` (орбитальная камера), `PropertyText` (панель свойств), `ViewBundle`
  (разбор пакета `view`), шейдеры `res/raw/viewer3d_{vert,frag}.glsl`, раскладка
  `activity_viewer3d.xml`, кнопка `btnOpen3d` («3D») на главном экране, строки на трёх языках,
  `uses-feature glEsVersion=0x00030000` (`required=true`).
- Поток: `.ifc` открывается сразу в просмотрщике (файл попадает в «недавние»); для DXF/DWG кнопка
  «3D» открывает тот же экран. Активность открывает **свою** сессию моста на копии файла в кэше
  (главная сессия не трогается). `Viewer3dLoader.load` зовёт `mesh_buffers` и `mesh_report`;
  вердикт Rust (`model_broken`, `suspect_units`, «нет геометрии») показывается плашкой, мы его
  не пересчитываем.
- Система координат — как в Rust: Z вверх, X на восток, Y на север; азимут по часовой от +Y;
  старт az 45°, el 30°, fov 50°, дистанция `R / sin(fov/2) · 1,08`. Камера, модель и GL-объекты
  трогаются только на GL-потоке (`queueEvent`), результаты — на главный поток через `Handler`.
- `SKMB` v1: заголовок 48 Б, записи 112 Б, локальные индексы, матрица элемента (column-major,
  координаты относительно `centre`). Просмотрщик склеивает всё в один буфер вершин (stride 20 Б:
  позиция, `uint` id | бит замкнутости, цвет `ubyte4`), индексы смещены глобально, зеркальные
  элементы перенавиваются. Непрозрачное — одним вызовом отрисовки; прозрачное — по элементам,
  от дальнего к ближнему, с blending и без записи глубины. Линии (чертежи) — `GL_LINES`.
- Шейдер: освещение как у растеризатора Rust (`k = 0,38 + 0,62·max(n·L,0)`, нормаль из
  `dFdx/dFdy`), сечение — `discard` по мировой Z, «шапка» среза цветом `#2B2F38` на обратной
  стороне замкнутых тел, выбранный элемент подкрашивается красным. Контуров нет.
- Выбор элемента: проход по id в тот же framebuffer с `scissor` вокруг касания (радиус 6 px),
  `glReadPixels`, ближайший ненулевой id; затем `get{guid}` → панель свойств. Для чертежа `get`
  не поддерживается (`not_supported_for_format`) — панель показывает только хэндл.
- Кнопки: «вид агента» (CPU-рендер Rust `view`, 1024×768, `iso_ne`, с текущим сечением и
  выбранным элементом, показывает время) и «FPS» (5 с вращения, считает средний FPS, p95 и
  худший кадр).
- Проверено на хосте (не на устройстве):
  - 28 юнит-тестов (`MeshModelTest`, `OrbitCameraTest`, `PropertyTextTest`, `ViewBundleTest`)
    на настоящем JUnit 4.13.2; камера и `MeshModel` совпадают с Rust в пределах ~1 px.
  - Шейдеры валидны для `glslangValidator`; та же последовательность загрузки, отрисовки и
    выбора выполнена на Mesa llvmpipe (ES 3.2) и сравнена с растром Rust:
    FZK — IoU силуэта 1,0000, id 98,4 %; сечение с шапкой — 0,9998; `3dsolids.dxf` — 1,0000;
    Duplex_MEP — 0,9998 (id 99,85 %); Clinic_HVAC — 0,9994 (id 98,45 %); выбор — 150 из 150.
  - Цвет на Duplex/Clinic: с обводкой Rust различие велико (обводка тёмная, у нас её нет);
    при выключенной обводке Rust медиана различия 0, p90 0 (Duplex: 1,5 % пикселей > 40,
    Clinic: 0,05 %). То есть шейдинг совпадает, различие — только контуры.
  - Линейные модели: `3dface.dxf` IoU 0,785, DWG 0,93 — разница растеризации 1-px линий,
    цвета идентичны.
- **Не проверено**: ни один вызов Android API не запускался на устройстве и не собирался с
  настоящим `android.jar` (первая настоящая компиляция — CI `assembleDebug`); шаг
  `testDebugUnitTest` и зависимость `org.json` для тестов не пробовались в настоящем Gradle;
  время загрузки крупных моделей (Clinic ≈ 5 с на хосте для `mesh_buffers`), ≥ 30 fps и время
  CPU-рендера «вид агента» на планшете — измеряет владелец; перенавивка зеркальных элементов
  проверена только синтетически (в фикстурах зеркальных элементов нет).
- Известные границы: нет контуров; 1-px линии тонкие на экранах с высокой плотностью;
  стекло — обычный blending (в Rust — дизеринг); касание в чертеже даёт только хэндл;
  `DEG_PER_PIXEL` 0,35 и пределы зума подобраны без устройства.

## 2026-12-04 — Фаза 4B: приёмка на планшете и ТЗ 11 (две находки)

- Приёмка владельца (планшет), P4B-1…10: все «да». FZK открывается меньше чем за секунду; Clinic
  открывается 3–5 с. Жесты, выбор элемента с панелью свойств, сечение, плашка `model_broken` для
  `1269--Project_IfcDuctFitting.ifc`, DXF/DWG «3D», регрессия 2D и экспорт текстов — как задумано.
- Замеры владельца (верховное ТЗ 7.8): «Вид агента» 1024×768 — FZK 82 мс, Clinic 76 мс (меши к этому
  моменту уже построены сессией при `mesh_buffers`, замер — только отрисовка и PNG). «Тест FPS»
  (5 с вращения): FZK 463 кадра (≈ 92 fps), 95 % кадров быстрее 20 мс, худший 33 мс; Duplex_MEP и
  Clinic_HVAC — по 461 кадру (≈ 92 fps), 20 мс и 60 мс. Требование ≥ 30 fps выполнено; показатель упирается
  в частоту обновления экрана и поэтому почти не зависит от модели.
- Находка 1: `example_2018.dwg` в 3D показывал «несколько линий». Причина (проверена по данным): 99,998 %
  вершин лежат в области 550 × 360 единиц, но в файле есть одиночные линии на расстоянии миллионов единиц,
  общая рамка получалась 3,4 млн × 2,5 млн и основной чертёж был в ~6000 раз меньше экрана. Исправлено
  в ТЗ 11: «Вписать» берёт рамку основной массы точек (без 2 % крайних с каждой стороны, поля 10 %), но
  только если полная диагональ больше неё более чем в 8 раз (на всех остальных проверенных файлах
  отношение ≤ 1,3, поведение не меняется); кнопка «Всё» (только когда есть выбросы) показывает всю рамку.
  Rust `view` («Вид агента») по-прежнему вписывает по полной рамке: для таких файлов агент увидит то же,
  что видел человек до исправления (в списке дел).
- Находка 2: IFC «пропадал» при возврате в приложение через иконку в панели задач планшета (через список
  недавних — не проверялось): виден главный экран. Причина (по коду и по описанию `singleTask`, на устройстве
  не воспроизводилась отдельно): `MainActivity` объявлена `singleTask`, запуск её лаунчером закрывает все
  активности над ней, в том числе просмотрщик. Исправлено в ТЗ 11: `ViewerMemory` помнит открытый файл, пока
  пользователь сам не вышел («Назад» / стрелка / открытие другого файла); `MainActivity.onNewIntent` при
  запуске лаунчером заново открывает просмотрщик (камера и сечение при этом сбрасываются).
- Не проверено: возврат через панель задач на устройстве после исправления; часть `MainActivity` в ТЗ 11
  мной не компилировалась (первая настоящая компиляция — CI).

## 2026-12-06 — Фаза 5: API для агента (cadtool, Intent, localhost HTTP) и исправление `view` на огромных чертежах

- Вся функциональность живёт в `cb_call`; три тонких транспорта (`cadtool`, Intent-приёмник, HTTP на
  127.0.0.1) лишь доставляют запрос. Общая точка входа без Android: `api_global::call(request, allow_path)`.
  Файлы по простому имени из каталога API (`cb_api_set_dir`); абсолютный `path` — только для доверенных
  транспортов (Intent / JNI / cadtool), для HTTP запрещён. Автооткрытие по `file`, не более 4 сессий
  API, вытесняются только открытые автоматически (LRU); изменившийся файл (размер, mtime) открывается заново.
- Новые операции: `info` для чертежей, `bbox`, `pick`, `units_report` (IFC и чертежи). Коды ошибок
  фиксированные: no_session, bad_args, not_found, not_supported_for_format, model_broken, io, internal;
  транспорты добавляют unauthorized / disabled / forbidden. Таблица код → HTTP-статус одна (в `status_of`).
- Исправление «3 линии» (находка 1 из приёмки 4B, в Rust): `view` / `view_set` вписывают по рамке основной
  массы (`fit:"auto"`: 2 % крайних по каждой оси, поля 10 %, только если полная диагональ > 8× ядра, минимум
  20 точек). Вес считается **по элементам** (две вершины рамки на отрисовку), не по вершинам: по вершинам
  на `example_2018.dwg` скрывалось 211 из 215 элементов. `fit:"all"` даёт честную полную рамку; любое другое
  значение кроме `"auto"` — `bad_args`; при `isolate_guids` не применяется. В ответе `fit:{mode, bbox,
  full_bbox, hidden_elements}`, внизу слева в картинке — пометка.
- Замеры (локально, `cadtool`): `example_2018.dwg` — `ortho_height` 2,76 млн → 20 675 единиц, скрыто 3
  элемента, виден настоящий чертёж. Из 32 файлов проверки режим `core` включился на 4 (`example_2000/2018`
  в `.dwg` и `.dxf`), у остальных 28 — `all`, скрыто 0, картинки не изменились.
- Единицы: IFC — все три размаха < 1 м или любой > 10 км → `suspect_units`; > 5 % сломанных мешей →
  `model_broken`. Чертёж — основная часть < 1 см или > 100 км (в метрах по `$INSUNITS`) → `suspect_units`;
  нет или неизвестная единица → `no_units`. Сначала полоса была уже, и чертёж 0,66 м помечался зря: расширено.
- Android: сокет даже на loopback требует `INTERNET`. Разрешение объявлено только ради локального API
  (по умолчанию выключен); исходящих соединений приложение не делает. Тексты «без интернета» в README, `ui_about_text`,
  fastlane и docs/FDROID.md переписаны; проверка `fdroid-check.yml` теперь допускает только `INTERNET`,
  `FOREGROUND_SERVICE`(`_DATA_SYNC`), `POST_NOTIFICATIONS`, `WAKE_LOCK` и падает на любом другом. Токен не попадает в бэкапы.
- Проверено локально: полный набор Rust-тестов (`--features cli`) — 0 ошибок; новые `view_fit` (5), `api_global`
  (14); Kotlin без Android (маршрутизатор, настройки, сервер) — 39 тестов через kotlinc + JUnit. **Не
  компилировалось мной**: `ApiService`, `ApiReceiver`, `ApiActivity`, `ApiRuntime`, правки `MainActivity`,
  манифеста и строк (нет Android SDK); `cadtool.yml` на CI не запускался. Первая настоящая сборка — у кодера.
- Ограничение: foreground-служба `dataSync` на Android 15 ограничена примерно 6 часами за сутки; по таймауту
  служба останавливается и в настройках API остаётся сообщение (`lastError`).

## 2026-12-07 — Фаза 6: правки агентом (`edit`, `edit_batch`, `undo`, `redo`, `history`, правила `save`)
- Один движок на оба вида файлов (`rust-bridge/src/edit.rs`); IFC-действия в `ifc_doc/ifc_edit.rs`. Правка =
  `{target, action, params}`: target — GlobalId (IFC) или handle в hex (чертёж). Всё в `cb_call`, поэтому те же
  операции доступны через cadtool, Intent и HTTP. Android-код не менялся.
- **Undo в IFC — не копии модели.** Библиотека `openbim-ifc` даёт `Inverse` (точный откат записей, возвращает
  порядок в файле и счётчик id → STEP после undo ×3 совпадает побайтно). Но `Inverse` применяется только к той
  ревизии модели, на которой записан, а сам undo ревизию двигает: цепочка из нескольких откатов вручную
  ломается на втором шаге (это была моя первая версия, тест «undo ×3 байт-в-байт» её поймал). Поэтому история
  — `ifc::History` (она перебазирует записи); пакет правок = один `Inverse::record` = один шаг. Чертёж: перед
  правкой копия `CadDocument` (клон), лимиты 20 шагов и 200 МБ (оценка `max(размер файла, 1 МБ) × 4` на шаг).
- Ревизия `rev` +1 на каждую применённую правку/пакет; undo/redo возвращают её; новая правка очищает redo.
  Отредактированная сессия закрепляется (`auto=false`): LRU API её не вытеснит, правки живут только в памяти.
  `unsaved` = ревизия не совпадает с последней записанной.
- **Проверка после правки (9.5).** До первой правки валидатор прогоняется один раз (базовые находки кешируются
  в сессии), после каждой — сравнение по ключу `rule|path|message`: в ответе только **новые** находки. FZK уже
  имеет 5 своих ошибок, правки их не считают. Атомарный пакет с новой ошибкой откатывается (`edit_failed`),
  одиночный `edit` остаётся с `warning_level:"error"`. Цена (debug-сборка, ПК): одна проверка всей модели ≈ 1 с на FZK и ≈ 10 с на
  Duplex (17,9 МБ); первая правка в сессии делает две проверки (базовую и после правки), следующие — по одной.
  Целиком `cadtool edit` (открытие + правка + запись с перечитыванием): FZK 1,2 с без проверки и 3,2 с с ней;
  Duplex 7,7 с и 27,5 с. Для серии правок есть `"validate": false`.
- IFC-действия: `set_attr` (тип значения берётся из схемы; ссылки, select и `GlobalId` отказ), `set_prop`
  (`apply_property_edits`; `null` удаляет), `move`/`rotate` (новые IFCCARTESIANPOINT/IFCAXIS2PLACEMENT3D,
  общий IfcLocalPlacement копируется перед правкой, дочерние едут с родителем; единицы модели учтены),
  `delete` (с каскадом: проёмы стены, проём окна, части агрегата, опустевшие связи, неиспользуемые наборы
  свойств; типы, материалы, единицы и owner history не трогаются; пространственная структура и проект — отказ),
  `retype`, `assign_storey` (**placement не пересчитывается** — отклонение: меняется только принадлежность).
  `add_wall`/`add_slab`/`add_opening` → `not_supported_for_format` (авторинг не входит в эту версию).
- Действия над чертежом: `set_layer` (слой создаётся), `set_color` (aci/rgb), `move`, `rotate`, `scale`,
  `set_text`, `delete`, `set_xdata_guid` (APPID `SKT`). Ограничение формата: в DXF/DWG R2000 нет true color —
  `rgb` сохраняется как ближайший ACI (проверено: 0,128,255 → ACI 150 = 0,127,255).
- **Правила `save` (9.4):** без цели — `bad_args`; запись поверх исходника только с `overwrite:true`; сначала
  `<имя>.partial`, проверка, потом переименование; каталог не создаётся. IFC: перечитывание, сравнение числа
  сущностей по классам и множества GUID, иначе `save_mismatch`. Чертёж: счёт тел ACIS (3DSOLID/REGION/BODY) до
  и после, меньше → `lossy_save` (если не `allow_loss`). Старое поведение «`file` без `session` = выход»
  убрано: `file` — вход, если нет `session`.
- Коды ошибок: добавлены `edit_failed` 422 (в пакете — `error.index`), `lossy_save` 422, `save_mismatch` 500;
  «нечего отменять» — `not_found`.
- cadtool: новая команда `cadtool edit FILE 'JSON' --save OUT | --overwrite` (правка и сохранение одним
  запуском: сессии между запусками нет).
- Проверено локально: полный набор Rust-тестов (`--features cli`), включая новые `edit_api` (22: set_attr →
  save → чтение, move ±1 мм, delete окна с проёмом без новых ошибок валидации, undo ×3 / redo ×3 байт-в-байт,
  атомарный откат пакета на лимите истории, DXF set_layer трогает только свой handle, SONSBEEK-V1 Sparingen.dwg:
  сдвиг линии на 100 → DXF → все остальные handle и координаты прежние, лимит 20 шагов, закрепление сессии).
  Не проверялось: поведение на планшете (изменений Android нет).

## 2026-12-07 — Фаза 6А: правка человеком в приложении (DXF/DWG и IFC), экран запуска, тексты, README
- **Ядро.** Всё, что делает пользователь, — те же запросы, что у агента (`edit`, `add`, `undo`, `redo`, `status`,
  `share`, `scene`, `save_as_dxf/dwg`, `save`). Для чертежей: `rust-bridge/src/draw_ops.rs` (добавление 11 типов,
  `set_geom`, `clone`, `mirror`, `explode`, линетип/вес линии, таблица слоёв, `get`, `pick_at`, `new_dxf`).
  Для IFC: `ifc_doc/ifc_author.rs` (`add_storey/wall/slab/column/beam/opening/door/window`, `clone`) через проверяемые
  пакеты библиотеки (`ifc::apply_authoring`): новый элемент — выдавленное тело, пакет проверяется на выпуске файла
  (IFC2X3/IFC4/IFC4X3), `undo` возвращает файл побайтно. Описание — `docs/API.md`.
- **Отклонения от спецификации 9А.** (1) `pick` в API уже занят (пиксельный выбор вида), поэтому выбор в единицах
  чертежа называется `pick_at`. (2) Вместо поля `info.rev` — отдельная дешёвая операция `status` (не читает документ).
  (3) Касание на холсте по-прежнему находит объект самим холстом (`DxfCanvasView.findNearestSelection`, нужен для
  подсветки сегмента); дальше всё идёт по handle из сцены через `get`/`edit`. `GeometrySelection` остался как модель
  подсветки холста, из `MainActivity` он ушёл. `pick_at` в интерфейсе не вызывается (оставлен для агента и для
  выбора среди перекрывающихся объектов — это можно добавить позже). (4) У IFC в 3D правка идёт с `"validate": false`
  (проверка всей модели — секунды на больших моделях; геометрия новых элементов проверяется библиотекой).
- **Что в Kotlin.** `DrawingEditor.kt`, `IfcEditor.kt` (тонкие клиенты API), `EditForms.kt` (формы из JSON `geom`),
  блок «Editing of the open drawing» в `MainActivity` и блок «editing of the model» в `Viewer3dActivity`. Удалён старый
  редактор на Kotlin-документе (история `DxfDocument`, шаблоны уголок/швеллер/двутавр/фланец/пластина, вставка
  по смещению, `exportEditedDxf`: он сохранял только текст). Теперь сохранение — запись сессии Rust.
- **Сессия и агент.** Приложение вызывает `share` для открытого чертежа/модели и раз в секунду читает `status`; если
  `rev` ушёл (правил агент), сцена перечитывается. Общая сессия занимает слот из `MAX_API_SESSIONS = 4`.
- **Несохранённое.** Флаг `dirty` ставится на каждую правку и снимается только после записи пользовательского файла
  (а не после записи в кэш): отмена выбора места в диалоге Android не стирает правки. Выход/открытие другого файла/новый
  чертёж спрашивают подтверждение. Смена языка (`recreate`) по-прежнему перезапускает экран без вопроса.
- **Экран запуска.** Системная заставка Android 12+ — только значок на однотонном фоне, широкая картинка там превращается
  в точку; поэтому `splash_icon` — иконка приложения в круге (холст 288 dp, круг 192 dp), а широкая картинка
  (`design/source/splash.png`) показана на стартовом экране как `drawable-nodpi/start_banner.jpg` (1440 px). Фон
  заставки (`splash_background`) считается из картинки. Короткая сторона исходника 887 px < 1080 из ТЗ 4Б: на
  планшетах с плотностью выше xhdpi баннер слегка растягивается. Старый `ic_sikkatu_logo_large` удалён.
  Иконки запуска (`mipmap-*`) и `fastlane/.../icon.png` владелец заменил вручную 2026-12-06 (коммит 76951db), а
  `design/source/app-icon.png` остался со старым рисунком — при перегенерации скрипт вернул бы старую иконку. Поэтому
  `app-icon.png` теперь вырезка 882×882 из `splash.png` (x 290..1172; совпадает с иконкой на фастлейне: среднее
  отклонение 2,2 из 255), `splash_icon` и `play-icon-512` сделаны из неё, а `mipmap-*` оставлены байт в байт как были
  (после запуска скрипта их надо вернуть `git checkout -- app/src/main/res/mipmap-*`: слой foreground у скрипта другой).
  `ic_launcher_background` (#986549) посчитан по старому рисунку; по новому среднее #67422E. Не менял: это вид иконки
  на лаунчерах, решение владельца.
- **Тексты.** «Mobile CAD Viewer», «Open DXF/DWG», «DXF готов — сохраняется только изменение текста» и прочее заменены
  на «редактор CAD и BIM» (RU/EN/ZH); README ×3 и fastlane (название, короткое и полное описание) переписаны. Список
  изменений fastlane (`changelogs/N.txt`) не тронут: он привязан к `versionCode` и пишется при «релиз».
- **`DxfLosslessEditor`** и сырой текст DXF (`rawDxf`) удалены в T16 (см. ниже).
- **Проверка Kotlin без Android SDK.** Обычная сборка недоступна (нет `android.jar`). Новые файлы, `Viewer3dActivity`
  целиком и блок правки из `MainActivity` (вынут и подан компилятору с заглушками сигнатур вспомогательных функций)
  проходят `kotlinc`. Остальные строки `MainActivity` (вызовы `guardUnsaved`, `attachEditor`, правка панели файла) и вся
  работа на устройстве не проверялись.

## 2026-12-08 — T16: сборка F-Droid, застрявший инструмент, новые инструменты, стадия С1 ТЗ 2

- **F-Droid не собрался на теге `v1.2.0`.** Проверка `fdroid-check.yml` требует файл
  `fastlane/metadata/android/<язык>/changelogs/<versionCode>.txt` (до 500 символов). Для `versionCode` 9 его не было
  (последний — 8.txt); локально воспроизведено: `tools/check_fdroid_metadata.py --release` падает именно на этом.
  Добавлены `changelogs/9.txt` (en-US, ru-RU, zh-CN), `docs/fdroid/com.sikkatu.sikkatucad.yml` приведён к 1.2.0 / 9, а
  `build-apk.yml` теперь гоняет ту же проверку на каждый push, чтобы забытый список изменений ловился до тега.
  Не исключено, что в `assembleRelease` есть и другие причины (lint release): журналов CI у автора патча не было.
- **Инструмент нельзя было сбросить.** Причины в `MainActivity`: строка «Закрыть измерение» была переведена как
  «Закрыть контур», режим измерения не имел переключателя, панель с кнопками закрывалась на первом касании холста, а
  «Назад» режим не сбрасывал. Теперь `setMeasureMode` — единственное место, которое синхронизирует холст, панель
  `MeasureBar` на листе (Стоп / Отменить точку / Очистить; для площади ещё «Замкнуть автоматически» и «Готово») и строку
  состояния; повторное нажатие на строку режима выключает его; «Назад» сбрасывает режим.
- **Новые инструменты рисования** (в Rust добавлены типы `LEADER` и `INSERT`, действие `make_block`, операции `blocks` и
  `measure`): умное перо (`SmartPen.kt`: штрих от руки → линия, окружность, прямоугольник или ломаная), круг по двум
  точкам, круг по трём, дуга по трём, выноска со стрелкой и заметкой, вставка блока и «Сделать блоком» из выбранного
  объекта. Длина, периметр и площадь выбранного объекта показываются в его панели. Инструмента «Изображение» нет: ядро
  (acadrust 0.5.5) не пишет растровые вставки; блок делается только из одного выбранного объекта (множественного выбора
  в приложении нет); заметка выноски в DXF — отдельный MTEXT, с самой выноской не связан.
- **С1 из ТЗ 2.** (1) JNI за флагом `android` (включён по умолчанию, сборка APK не меняется): `cadbridge` с
  `default-features = false` не тянет `jni`; шаг «Library without JNI» в `cadtool.yml`; эталон символов
  `tests/golden/jni_symbols.txt` сверяется тестом `jni_symbols.rs` (с исходником и с `CadBridge.kt`) и шагом CI по
  настоящему `libcadbridge.so`. (2) Копия IFC (`clone`) не несёт набор `SKT_Element` ни у элемента, ни у скопированных
  проёмов и заполнений; у исходника он остаётся; у DXF копия не несёт XDATA `SKT`. (3) Касание, которое холст не узнал
  (текст, блок, размер), уходит в `pick_at`, найденный объект подсвечивается рамкой. (4) Удалены `DxfLosslessEditor.kt`
  и `rawDxf`. (5) `docs/API.md`: операции `blocks` и `measure`, типы `LEADER` и `INSERT`, `make_block`, раздел 8
  «Use as a Rust library».
- **С5.4 (частично).** Если у выбранного элемента IFC `SKT_Element.locked` = true, перед правкой показывается
  предупреждение; правка не запрещается. Сам набор `SKT_Element` панель свойств показывала и раньше как обычный набор.
- **Не сделано из ТЗ 2:** С2 (штриховка, таблицы, числа размеров), С3 (тяжёлый IFC), С4 (обмен), С5.1–5.3 (`slide`,
  `resize_opening`, `move_normal`), С6.1–6.2 (слой-«текущий» в панели и полилиния касаниями уже есть в живом рисовании,
  отдельного выбора слоя нет), С7 (выбор и привязки только в Rust), С8, С9.
- **Не проверялось на устройстве и в CI.** Сборка APK и работа на планшете недоступны автору патча; Kotlin
  проверялся тестами на JVM и компилятором с заглушками Android (все новые файлы, кроме `MainActivity`,
  `DxfCanvasView`, `Viewer3dActivity`, которые прочитаны вручную). Шаг сверки символов в `build-apk.yml` не запускался.

## 2026-12-08 — T17: стадии С5, С6.1 и С2.3 ТЗ 2

- **С5 — проём, окно, дверь, стена (`ifc_doc/ifc_opening.rs`).** Три действия правки IFC: `slide` (сдвиг вдоль оси стены
  вместе с заполнением), `resize_opening` (ширина, высота, отметка низа проёма) и `move_normal` (стена поперёк оси вместе
  с проёмами и заполнениями). Цель — дверь, окно или проём (для `move_normal` — стена); стена находится через
  `voided_element_of`, заполнения — через `fillings_of`. Ось стены — её представление `Axis` (прямая ломаная), иначе
  локальная ось X; ответ говорит, какая использована (`axis_from`). `slide` не даёт выйти за стену (допуск 1 мм) и
  пересечь соседний проём. `resize_opening` пересобирает два выдавливаемых прямоугольника проёма заново (новые
  профили, не правка общих), обновляет `BoundingBox`, `OverallWidth` и `OverallHeight` заполнения и сверяет итог с
  заказанным; центр вдоль стены остаётся. Каждая правка атомарна: любая ошибка откатывает всё, `undo` возвращает файл
  побайтно.
- **Что C5 не делает (сказано в `warnings` ответа).** Тело окна или двери (составные элементы, `IfcMappedItem`, BREP) не
  перестраивается — меняются только размеры в атрибутах; проём с профилем `IFCARBITRARYCLOSEDPROFILEDEF` (в FZK-Haus
  таких два) отклоняется как `not_supported_for_format`; соседние стены, соединённые `IfcRelConnectsPathElements`, при
  `move_normal` не двигаются (имена в `warnings`). В ТЗ 2 п. 5.2 требовался пересчёт тела заполнения — это сознательное
  отступление. В форме `move_normal` нет стрелки направления (п. 5.3).
- **Проверено.** `tests/ifc_opening.rs`: 9 тестов на собранных стенах и окнах обеих раскладок (окно относительно
  проёма и относительно стены) и обход всех дверей и
  окон `fzk.ifc`: каждое действие либо выполнено (и `validate.new_errors` = 0, `undo` возвращает файл), либо отклонено
  с понятной причиной (16 сдвигов, 14 изменений размера, 2 отказа из-за профиля `IFCARBITRARYCLOSEDPROFILEDEF`).
  Не проверялись: открытие результата в сторонних просмотрщиках, стены с кривой осью, другие образцы IFC (`arch.ifc`, `duplex.ifc`).
- **Кнопки (Viewer3dActivity).** В панели правки IFC после выбранного элемента — группа из трёх кнопок («Сдвинуть по стене»,
  «Размер проёма», «Сдвинуть стену поперёк»), у каждой значок и подсказка. Пустое поле формы «Размер проёма»
  оставляет этот размер как есть. Если в ответе есть `warnings`, баннер говорит, что тело заполнения не менялось.
- **С6.1 — слой чертежа.** Выбор текущего слоя в панели рисования (`DrawPanel`, список слоёв чертежа); выбор хранится
  в `MainActivity.drawLayer` и уходит в `DrawTool.layer` при каждом новом объекте. Пока слой не выбран, объект идёт на слой выбранного объекта, иначе на `0`; выбор, которого уже нет в чертеже, игнорируется.
  С6.2 (полилиния касаниями) в живом рисовании уже была.
- **С2.3 — числа и стрелки размеров (`dim_build.rs`).** Размер без своего блока `*D…` теперь рисуется из стиля размеров:
  две выносные линии, размерная линия с двумя стрелками (треугольник `DIMASZ` или засечка `DIMTSZ`, оба умножены на
  `DIMSCALE`) и число (`DIMLFAC`, `DIMRND`, `DIMDEC`, `DIMZIN`, `DIMDSEP`, `DIMPOST`, `<>` в замене текста). Раньше
  `acadrust::explode_dimension` давал три линии без стрелок и число с четырьмя значащими знаками при высоте 2,5.
  Радиус и диаметр сохранили простую геометрию, но получили число по стилю. Угловые, координатные и дуговые размеры не
  менялись. Размер с блоком рисуется из блока, как и раньше.
- **Стиль новых размеров.** `DimStyle::new` в `acadrust` даёт высоту текста 0,18 — на чертеже в миллиметрах число
  невидимо. Поэтому `draw_ops::add` теперь назначает размеру без стиля (или со стилем `Standard`) стиль `SKT_<размер>`:
  текст и стрелки около 1/30 длины, округлённые до 1, 2, 2,5 или 5 степени десяти. Свой стиль чертежа не трогается.
- **Не сделано из ТЗ 2:** С2.1 (штриховка), С2.2 (таблицы), С2.4 (векторный шрифт), С3 (тяжёлый IFC), С4 (обмен),
  С7, С8, С9.
- **Не проверялось на устройстве и в CI.** Сборка APK, планшет, журналы CI недоступны автору патча. Kotlin проверялся
  тестами JVM и компилятором с заглушками Android; `MainActivity`, `DrawPanel` и `Viewer3dActivity` целиком не
  собирались.

## 2026-12-08 — T18: стадии С2 (штриховка, таблицы, шрифт) и С4 (обмен, ядро) ТЗ 2

- **Штриховка (`hatch_build.rs`, `fill.rs`).** `HATCH` рисуется заливкой и линиями. Контуры (`BoundaryEdge::Polyline`,
  остальные виды рёбер сведены к ломаным) идут в примитив сцены `FILL` (`{"k":"FILL","loops":[[x,y,z,…],…]}`), область
  определяет правило чётности (отверстия и острова как в файле). Узор — линии `HatchPatternLine`, обрезанные по области;
  масштаб и угол узора в файле **уже учтены**, поэтому они не применяются повторно (ТЗ 2, п. 2.1 требовал обратного — это
  было ошибкой ТЗ). Пределы: 20 000 отрезков на штриховку, 400 000 на сцену (`HATCH_SEGMENTS`); сверх — в `warnings`
  (`hatch_without_boundary`, `hatch_too_many_loops`, `hatch_pattern_missing`, `hatch_pattern_too_dense`).
- **Таблицы (`table_build.rs`).** `ACAD_TABLE` рисуется линиями сетки и текстом ячеек (объединённые ячейки учтены).
  Блок `*T…` у таблицы, если он есть, остаётся приоритетным.
- **Шрифт (`font.rs`, `assets/`).** Векторный текст в `view`: встроенный DejaVu Sans (подмножество 23 КБ, лицензия
  Bitstream Vera; см. `NOTICE.md` и `rust-bridge/assets/README.md` — команда сборки подмножества), разбор `ttf-parser`,
  триангуляция контуров `earcutr`. Размер текста — высота заглавной буквы; выравнивание TEXT/MTEXT не применяется
  (левая база в точке вставки, как и раньше). Надписи-метки `view` сохраняют регистр. Старый шрифт 5×7 удалён.
- **`view_bounds`.** Штриховка и таблица считаются в границах один раз на `handle` (1297 отрезков узора в SONSBEEK
  смещали устойчивое окно и срезали верх чертежа).
- **`pick_at`.** Внутри `FILL` расстояние — `tol * 0.5`: линия, лежащая поверх штриховки, выигрывает.
- **Эталоны и счётчики, изменившиеся закономерно.** `tests/golden/mep_sonsbeek_bg_water_gas_cv.json` (`prims` 6593 → 6527,
  digest; проверено глазами: 22–23 `FILL`); `tests/dxf_open.rs`: `ocs-faces` 9 → 2, `example_2000/2018.dxf` 230 → 1560.
- **С4 — папки (`ApiRouter.kt`, `api_global.rs`).** Имя файла — `ПАПКА/ИМЯ` или `ИМЯ` (один уровень). `GET /files?folder=`,
  `sha256` в списке (кэш по (размер, `mtime`)), пределы 512 файлов и 1 ГиБ (409 `io`). `sweep()` чистит только **одиночные**
  файлы старше суток; папки не удаляются никогда (владелец решает срок хранения).
- **С4 — паспорт (`edit.rs`, `sha256.rs`).** `save` с `"passport": true` пишет `ИМЯ.json` рядом (временный файл → переименование) и
  возвращает паспорт. `source.sha256` считается при `open_path` по прочитанным байтам: замена файла на диске при открытой сессии
  его не меняет. Журнал (`JRec`) хранится отдельно от 20-шаговой истории, предел 10 000 (`journal_dropped` в паспорте, если
  старые ушли); пакет даёт несколько записей с одним `rev`, `undo`/`redo` двигают записи туда и обратно. В `history` у записей
  появились `params` и `at`.
- **С4 — `show` (`exchange.rs`).** Очередь в Rust: экран включён — `ready` и ответ `{"shown":true}`; выключен — `pending`
  (последний на папку, не больше 64) и `{"shown":false,"pending":true}`. Служебные операции `show_pending`, `show_take`,
  `ui_state` запрещены для HTTP (`forbidden`), но доступны `cadtool` и Intent (там разрешён `path`): держатель токена
  Intent может объявить «экран включён». Состояние живёт в процессе и теряется вместе с ним.
- **Приложение.** `DxfFill` в `Models.kt`, чтение `FILL` в `SceneLoader`, заливка с чётностью (`Path.FillType.EVEN_ODD`, 50 % непрозрачности,
  как у `FACE`) и выбор касанием в `DxfCanvasView`. Контур `FILL` — тройки `x, y, z`, как у `POLY`/`FACE`.
- **Проверено.** Весь набор Rust в debug, `cargo test --features cli --no-fail-fast`: 262 теста, 0 падений (в CI идёт `--release`; это я не гонял). `tests/scene_hatch_table.rs` (8), `tests/passport.rs` (5: папки, журнал, пакет, предел журнала, очередь
  `show`), модульные тесты `fill`, `hatch_build`, `table_build`, `font`, `sha256`, `exchange`; снимок `example_2018.dwg` с текстом,
  штриховкой и таблицей просмотрен глазами. Kotlin (JVM): `ApiRouterTest` (31), `SceneLoaderFillTest` (3, через компилятор с заглушками).
- **Не сделано из С4 (экран).** «Входящие» (4.2), «Сохранить» рядом с источником из приложения (4.3, сам вызов `save` с паспортом
  работает через API), опрос очереди `show` и `ui_state` из активити (4.4), полоса «файл обновлён» (4.5), «Показать в модели» (4.6).
  Также не сделаны С3, С7, С8, С9.
- **Не проверялось на устройстве и в CI.** Сборка APK, планшет, журналы CI недоступны автору патча. `DxfCanvasView` целиком
  не собирался (нет заглушек); заливка и выбор `FILL` в канве проверены только чтением кода.

## 2026-12-08 — T19: стадия С4 (экран), стадия С3 (тяжёлый IFC), срок хранения папок

- **Срок хранения.** `ApiRouter.sweep()`: одиночные файлы старше суток по-прежнему удаляются; **папка уходит целиком**, когда её
  самый новый файл старше **30 дней** (один свежий файл сохраняет все остальные); пустая папка удаляется сразу. `DELETE` последнего
  файла папки тоже убирает папку. Решение владельца (22:39), `docs/API.md` п. 5 обновлён.
- **«Входящие» (`InboxActivity`, `ExchangeInbox.kt`).** Папки каталога API, самая свежая первой: заголовок из `folder.json`
  (иначе имя), число файлов, размер, время; метки «новое» (файл не открывали), «обновлено» (изменён после открытия), «просили
  показать» (`show_pending`). Какую версию файла открывали, хранится как время изменения по имени (`seen:ПАПКА/ИМЯ`, те же
  `api_prefs`, вне резервной копии). Показываются только `ifc`, `dxf`, `dwg`; паспорт `*.json` и `folder.json` — нет. Список
  пересматривается раз в 2 с и перерисовывается только при изменении. Вход — «Настройки → Входящие».
- **Открытие на месте.** Файл папки открывается без копии (`SceneLoader.apiFileOf`, `Viewer3dActivity.apiFile`): ядро знает его
  настоящее имя, и в паспорте правки `source.name` — это он, а не `scene_src.dxf`. Такие файлы не попадают в «Недавние» (через
  30 дней их уже не будет; вернуться к ним — через «Входящие»).
- **«Сохранить» (4.3).** Для файла из папки (чертёж — панель «Файл», IFC — панель правки) пишет `ИМЯ.edited.РАСШ` и паспорт
  `ИМЯ.edited.json` рядом (`ExchangeInbox.editedName`; у уже `.edited` файла имя то же). Источник не трогается. Кнопки «Сохранить
  как…» (выбор места) остались. Своё сохранение не отмечается как «новое».
- **`show` в приложении (4.4).** `ForegroundTracker` (один на процесс, ставится из `MainActivity` и `Viewer3dActivity`) считает
  запущенные экраны, сообщает ядру `ui_state`, пока экран включён опрашивает `show_take` (≈0,8 с) и открывает последний запрос в
  главном экране или в 3D (`select` — GlobalId или handle). Из фона ничего не запускается: запрос ждёт в ядре, «Входящие» его
  отмечают. Если на экране 3D есть несохранённые правки, запрос ждёт (3D-просмотр закрылся бы под ними). `highlight` и `isolate`
  принимаются и игнорируются экраном (T20).
- **С3: тяжёлый IFC** (`tests/heavy_ifc.rs`). Синтетический дом (2 этажа, 8 стен, 2 плиты, 6 колонн, 6 свай, ростверк) и до тысяч
  `IfcReinforcingBar`, текстом STEP, в двух видах: у каждого стержня своё тело (`IfcSweptDiskSolid`) или одно общее через
  `IfcMappedItem`; ещё гнутые стержни. Тесты: у каждого класса есть сетка в обоих видах, гнутые стержни получают сетку.
  `write_heavy_files` (игнорируется) пишет файлы по 5000 стержней (`HEAVY_OUT`), в репозиторий они не кладутся.
  **Замер на x86** (релизная сборка без LTO, 2 ядра, `cadtool report`, один запуск на файл; пик памяти — `ru_maxrss` процесса;
  во всех четырёх файлах получено по 5023 элемента, отказов нет):

  | файл (5000 стержней) | размер | `mesh_ms` | `report` целиком | пик памяти | `mesh_buffers` (процесс) |
  |---|---|---|---|---|---|
  | прямые, своё тело у каждого | 2,81 МБ | 371 мс | 1,03 с | 45 МБ | 0,56 с (медиана из трёх) |
  | прямые, общее тело (`IfcMappedItem`) | 2,61 МБ | 442 мс | 1,00 с | 44 МБ | 0,72 с |
  | гнутые, своё тело | 3,38 МБ | 1639 мс | 2,21 с | 78 МБ | 1,96 с |
  | гнутые, общее тело | 2,61 МБ | 1979 мс | 2,42 с | 72 МБ | 2,04 с |

  Для гнутых 3,99 млн индексов (для прямых 0,49 млн). Общее тело на x86 времени не экономит; число вершин в выдаче одинаково в обоих видах (90 904 и 675 904), то есть тело в
  выдаче развёрнуто по экземплярам (об этом шаг 3.3 (а) ТЗ 2). **Это не планшет**: время до первого кадра, `dumpsys meminfo` и FPS (ТЗ 2, п. 3.2) измеряет кодер; цель —
  не дольше 30 с и без нехватки памяти. Если не достигнута — шаги 3.3 ТЗ 2 по одному, с замером до и после.
- **Проверено.** Rust: `heavy_ifc` (2 теста). Kotlin (JVM): `ApiRouterTest` (34, из них 4 новых на срок хранения),
  `ExchangeInboxTest` (10), `ShowRequestTest` (1), `MeshModelTest` (13, `idOf`), `ResourceStringsTest` (7, строки в трёх
  языках) и прежние классы. Через компилятор с заглушками Android собраны `ShowRequest`, `ExchangeBridge`, `ForegroundTracker`,
  `ExchangeInbox`, `InboxActivity` (проверка типов по моим заглушкам, не настоящая сборка).
- **Не проверялось.** Сборка APK, CI, планшет. `MainActivity`, `Viewer3dActivity` не собирались вообще (заглушек под них нет):
  правки в них небольшие и описаны в ТЗ 19, но компилятор их не видел. Поведение `ForegroundTracker`, `InboxActivity`, открытия
  на месте и «Сохранить» на устройстве не запускалось.
- **Не сделано.** Полоса «файл обновлён» (4.5), «Показать в модели» (4.6), подсветка и изоляция в 3D по `highlight`/`isolate`;
  С7, С8, С9.

## 2026-12-08 — T19b: цепочка журнала в паспорте, значок «Входящих»

- **Цепочка журнала (`edit.rs`: `Prior`, `read_prior`, `passport_of`; `lib.rs`: `open_path`).** При открытии файла ядро ищет рядом
  паспорт (`ИМЯ.json`). Если формат `sikkatucad-edit`, версия 1 и `saved.sha256` равен хешу только что прочитанных байтов,
  цепочка продолжается: в новом паспорте `source` остаётся тем, с чего началась правка, `previous` — файл, с которого начался
  этот сеанс (прежний `saved`), `journal` — старые записи и затем записи сеанса, у каждой `session`, `sessions` — число сеансов.
  Паспорт без `session` и `sessions` (T18) читается как один сеанс. Предел 10 000 записей общий, `journal_dropped` суммируется.
  `undo` и `history` относятся только к текущему сеансу (старые записи — не шаги). Битый паспорт, чужой формат, другая версия,
  файл, изменённый после паспорта, и папка вместо файла — цепочка начинается заново. Открыть исходный `model.ifc` — тоже новая цепочка.
  Паспорт всегда содержит `sessions` и `session` у записей (у первого сеанса — 1).
- **Значок (`InboxBadge.kt`).** В шапке главного экрана, перед «Открыть», небольшая кнопка с папкой и числом: сколько файлов с метками
  (новое, обновлено, просили показать). Скрыта, пока меток нет; смотрит каталог раз в 3 с, пока экран включён. Нажатие открывает «Входящие».
  Число без подписи, пояснение — во всплывающей подсказке.
- **Проверено.** Rust: `tests/passport.rs` — 9 тестов, из них 4 новых (цепочка на трёх сеансах с `undo`; подмена файла; битые и чужие
  паспорта; паспорт первого выпуска и предел цепочки). Полный набор Rust в debug (`cargo test --features cli --no-fail-fast`): 268 тестов, 0 падений, 1 игнорируемый (в CI идёт `--release`, его я не гонял). JVM: `ExchangeInboxTest` (11).
  `InboxBadge` собран только против моих заглушек Android. `MainActivity` по-прежнему не собирался.

## 2026-12-09 — T20: стадия С7 (выбор и привязки в Rust), С4.5, С4.6, подсветка и «только эти» в 3D

- **С7, ядро (`snap.rs`, `draw_ops.rs`, `lib.rs`, `api_global.rs`).** Новые операции: `snap_at {x, y, tol, kinds?, skip_layers?}`
  (виды `end`, `intersection`, `mid`, `center`, `node`, `nearest`; при нескольких в допуске побеждает сильнейший в этом порядке,
  внутри вида — ближайшая точка; пересечение — двух разных объектов, отрезок/окружность/дуга) и `measure_points {points, kind}`
  (`distance`, `angle`, `area`; сессия не нужна). `pick_at` получил `geom: true`: в ответе формы для обводки (`line`, `poly`,
  `circle`, `arc`, `point`; штриховка отдаёт контур), при очень большом объекте — `geom_truncated` и обводится `bbox` (предел 4000 точек на ответ).
  Сцена для касаний (`PickIndex`: сцена, рамка каждого примитива, подряд идущие примитивы одного handle, рамки по 32 сегмента
  для длинных контуров) строится при первом касании и живёт в сессии до изменения чертежа (`cad_mut()` и `edit::run` её сбрасывают;
  `edit.rev` для этого не годится — после `undo` он не растёт). Свыше 300 000 примитивов сцена не хранится, а строится на касание.
  Блок отвечает как свой INSERT (handle до первого `/`), как и раньше.
- **С7, Kotlin.** Из `DxfCanvasView.kt` ушли `findNearestSelection`, `snapMeasurementPoint` (теперь спрашивает `snap_at`),
  `projectPointToSegment`, `computeAngle`, `distance` и вся геометрия выбора; из `Models.kt` — `GeometrySelection`. Вместо неё
  `Picked.kt` (`PickShape`, `Picked.fromHit`, `Picked.ofBox`): холст рисует обводку по формам из ответа, ничего не зная о том, как
  объект найден. Касание → `DrawingEditor.pickAt(..., geom = true)` на рабочем потоке → `setSelection` и панель объекта.
  Подписи видов привязки: `snap_center`, `snap_node`, `snap_cross` (en, ru, zh).
- **Замер С7 (x86-64, release без LTO, 200 касаний, допуск = 1 % большей стороны чертежа; планшетных чисел нет).**

  | Файл | `pick_at` «в стороне» p95 | `pick_at` «на чертеже» p95 / max | `snap_at` «на чертеже» p95 / max | первое касание (строит сцену) |
  |---|---|---|---|---|
  | `roundtrip/example_2000.dxf` (68 объектов, одна замкнутая полилиния на 185 тыс. вершин) | 0,04 мс | 3,0 / 4,8 мс | 0,24 / 6,7 мс | 18 мс |
  | `SONSBEEK-V1 Sparingen.dwg` (~350) | 0,07 мс | 0,13 / 0,18 мс | 0,07 / 0,09 мс | 2 мс |
  | `SONSBEEK-V1 Water+Gas+CV.dwg` (~6800) | 0,23 мс | 1,5 / 2,1 мс | 0,21 / 0,26 мс | 10 мс |

  Первый вариант `snap_at` на самом тяжёлом файле давал p95 21 мс: перебирались все 185 тыс. сегментов. Исправлено рамками по 32
  сегмента, сужением радиуса поиска по мере находок и расстояниями без корня (проверено независимым перебором в тесте
  `long_outlines_answer_like_a_full_scan`: 300 касаний по открытой и замкнутой полилинии, все виды). Планшет в 2–4 раза медленнее
  x86-64: запас до 16 мс есть, но проверяется приложением, а не этим замером.
- **С4.5 (`api_global.rs`, `MainActivity.kt`).** `status` отдаёт `source_sha256` (хеш файла, как его прочитала сессия) и `disk_changed`
  (длина или время файла отличаются от прочитанных; своё сохранение поверх исходника не считается). Опрос раз в секунду смотрит
  файл папки обмена: хеш такой же — ничего; другой и правок нет — сессия тихо читается заново (новая сессия, масштаб, сдвиг листа,
  слои и выбранный элемент остаются); другой и правки есть — полоса «Файл обновлён внешней программой»: «Открыть новую версию»
  (правки пропадают) или «Оставить мою» (паспорт сохранит прежний `source.sha256`: источник сессии — то, что она прочитала при
  открытии, а не файл на диске). Файл моложе 0,7 с не трогается (пишется). Нечитаемый файл оставляет старую сессию и больше не
  пробуется, пока не изменится снова. Идущее рисование откладывает перечитывание. 3D-просмотрщик работает на копии и за файлом не следит.
- **С4.6 (`MainActivity.kt`).** У объекта чертежа из папки обмена, у которого есть GlobalId, поиск `.ifc` с этим GlobalId в той же
  папке идёт на рабочем потоке (`ExchangeInbox.ifcWithGuid`); найден — в панели кнопка «Показать в модели» (значок-куб, подсказка),
  открывает 3D с выбранным элементом, чертёж остаётся открытым.
- **Подсветка и «только эти» (`ShowRequest.kt`: `ViewFilter`, `Viewer3dLoader.kt`, `Viewer3dActivity.kt`, `MainActivity.kt`).** Списки
  `highlight` и `isolate` из `show` доходят до 3D-просмотрщика через Intent и входят в запрос `mesh_buffers` (`filter.isolate_guids`,
  `highlight`); они часть сетки, поэтому все перезагрузки после правок передают их заново. Кнопка «Вся» снимает их и возвращает
  выбранный элемент. Для чертежей (2D) подсветка и изоляция не реализованы: `select` работает, `highlight` и `isolate` игнорируются.
- **Проверено.** Rust, полный набор в debug (`cargo test --features cli`): 279 тестов, 0 падений, 2 игнорируемых (замер и один тяжёлый
  IFC; было 268 и 1). Новые: `pick_snap.rs` (6 + замер), `draw_ops.rs::status_tells_when_the_file_under_the_session_changed`,
  4 модульных теста `snap.rs`. JVM (16 классов, на моих заглушках): `PickedTest` (6) и `ShowRequestTest` (2) новые, остальные зелёные.
  `DxfCanvasView.kt`, `Picked.kt`, `DrawingEditor.kt` собираются против заглушек Android (`kotlinc`, код 0). **Не собирались:**
  `MainActivity.kt`, `Viewer3dActivity.kt`, `activity_viewer3d.xml` (нет Android SDK) — их проверяют CI и планшет. SPDX и проверка
  лицензий чисты.

## 2026-12-09 — Что осталось по ТЗ 2 и от чего оно зависит (С8, С9)

- Всё, что не ждёт SIKKATU, сделано в T16–T20. Остались два этапа.
- **С9 («Действия проекта» у элементов): не начинать, пока не готовы эти пункты SIKKATU:**
  - PR 2.2 и 2.3 (фаза 2);
  - PR 6.7 (HTTP-сервер) и PR 6.10 (`out.publish`) (фаза 6);
  - PR 7.2, 7.3 и 7.4 (фаза 7: блокировки, операции над проёмами, `edits.fetch` и `edits.import`).

  Состояние SIKKATU на 2026-12-09: фаза 1 примерно на 25 %, весь проект около 5 %, крейт `sikkatu-api` пока заглушка.
  Подробное ТЗ С9 пишется после PR 6.7: до него нет ни каталога операций, ни схем аргументов, и писать его не из чего.
- **С8 (новые версии `acadrust` и `openbim-ifc`):** от SIKKATU код не нужен. Проба идёт в отдельной ветке и только по решению
  владельца; тот же `rev` ставится в SIKKATU отдельным PR в тот же день, иначе версии библиотеки у двух проектов разойдутся.
- **Не сделано и вне этих этапов (не потеряно):**
  - `highlight` и `isolate` для чертежей (2D): `show` выделяет только `select`; нужно, когда внешняя программа начнёт присылать их для листов;
  - 3D-просмотрщик работает на копии файла и за файлом на диске не следит (С4.5 сделан для чертежей);
  - числа с планшета: С3 (время до первого кадра, память, FPS на тяжёлом IFC) и С7 (p95 касания и привязки; цель ТЗ 2 — не больше 16 мс).

## 2026-12-09 — Выпуск 1.3.0 (версия 10)

- `app/build.gradle.kts`: `versionName` 1.3.0, `versionCode` 10; `changelogs/10.txt` (en-US, ru-RU, zh-CN, до 500 знаков);
  `CHANGELOG.md` — полный список всего, что добавлено после 1.2.0 (T16–T20); `docs/fdroid/com.sikkatu.sikkatucad.yml` приведён к
  1.3.0 / 10 (`commit: v1.3.0`); пример `GET /health` в `docs/API.md` показывает 1.3.0; в `docs/FDROID.md` в список выпуска
  добавлены `CHANGELOG.md`, рецепт и GitHub Release.
- Тег `v1.3.0` ставится сразу после мержа, по решению владельца (2026-12-09), до приёмки T16–T20 на планшете. На устройстве эти
  стадии не запускались ни разу (`MainActivity`, `Viewer3dActivity` и вёрстка 3D автор патчей не собирал, их собирает CI кодера).
  Найденные при приёмке ошибки исправляются в 1.3.1; тег `v1.3.0` не переставляется.
- F-Droid: заявка закрыта правилом трёх месяцев публичной разработки (первый публичный коммит 2026-10-02), повторная подача —
  не раньше января 2027 (напоминание 2027-01-02). Тег `v1.3.0` и рецепт к тому времени готовы; F-Droid берёт текст из тега.

## 2026-12-09 — T23: T22 и замечания первой приёмки на планшете (для 1.3.1; версия и тег не менялись)

- **README в приложении.** Текст `ui_readme_full` был сжатой копией README.md (5 заголовков, длинные пункты) и расходился с ним.
  Теперь три строки (`values`, `values-ru`, `values-zh`) делает `tools/sync_readme.py` из `README.md`, `README.ru.md`, `README.zh.md`:
  без заголовка, ссылок на языки, картинки, блоков кода и раздела о сборке; сломанные переносы склеены, `[текст](https://…)`
  превращается в `текст (https://…)`. `python3 tools/sync_readme.py --check` запускается в `build-apk.yml`; после правки любого
  README надо выполнить `python3 tools/sync_readme.py` и закоммитить результат. `ResourceStringsTest` проверяет, что у трёх
  языков одинаковые заголовки в одинаковом порядке.
- **Диалог README.** Ссылками становится только то, что начинается с `http(s)://` (раньше `API.md` и `127.0.0.1` превращались
  в ссылки); заголовки трёх уровней разного размера (20, 18, 15).
- **«Входящие».** Тема без панели действий не рисует `title`, поэтому экран был пустым полем без названия и без «Назад».
  Добавлена шапка: кнопка «Назад» (значок и подсказка) и название экрана или папки.
- **«Входящие».** Показывают только папки (`PUT /files/ПАПКА/ИМЯ`), одиночные файлы (`PUT /files/ИМЯ`) там не видны — так задумано в С4.2.
  Экран «API для агентов» получил такую же шапку (кнопка «Назад» и название).
- **Измерения: ошибка.** Числа измерения (длина, угол, площадь) приложение берёт у ядра операцией `measure_points` через сессию
  открытого файла (`cb_call`). Этот путь операцию не знал (она была только в глобальном входе): ответ «unknown op» проглатывался,
  на экране были 0.00, а у длины ничего. Исправлено в `api_global::run_op`. Тест `tests/measure_jni.rs` (без исправления падает с
  «unknown op: measure_points»), тест `every_listed_op_is_known_through_the_session_entry_too` проверяет этим путём все
  операции списка (старый тест ходил в глобальный вход и не мог это заметить). Если расчёт не удался, строка показывает причину
  («Не удалось измерить: …»), а не нуль.
- **Кнопки измерения.** Нижний ряд (остановить, отменить точку, очистить) был MATCH_PARENT в вертикальном столбце и сжимался до
  ширины верхнего ряда площади: подписи обрезались «…», третья кнопка пропадала. Теперь оба ряда WRAP_CONTENT.
- **Подпись «Height».** Автоподпись писала «High» (ru «Высокий»): теперь «Height» («Высота»).
- **Удаление стены.** Удаляется стена и её проёмы; окна и двери остаются (решение владельца: удаление стены — это удаление стены).
  Ответ `edit` с действием `delete` перечисляет оставшиеся окна и двери в `orphaned_fillings` (GlobalId), приложение пишет
  «Без стены остались двери и окна: N». Тест `deleting_a_wall_leaves_its_window_and_names_it`.
- **Агентский вид «как на экране».** В диалоге кнопка переключает вид: изометрия с северо-востока (по умолчанию, как у агента) или
  камера экрана (`eye`, `target`, `fov` из `OrbitCamera` плюс центр модели, читаются в потоке GL). Подпись диалога называет вид.
  Кадр 1024×768 с другим отношением сторон, чем экран, поэтому кадрирование может отличаться.
- **Сообщения об ошибках на трёх языках.** Агентам по-прежнему английский `msg`. Приложение показывает ru/zh через `CoreMessages.kt`
  (`DrawingEditor.message`): 46 правил (точный перевод частых сообщений со значениями) и слово по коду ошибки для остальных, английский
  текст идёт после двоеточия. Язык — `Locale.getDefault()` (его ставит `MainActivity`). Связь с ядром: `tests/messages_sync.rs`
  читает `CoreMessages.kt` и падает, если текст правила больше не встречается в исходниках Rust. Меняете сообщение в Rust — меняйте
  правило; новое сообщение, которое может увидеть человек на экране, — добавьте правило. Переписаны по-английски: «the target of an
  opening must be a wall (IfcWall), not X», «delete works on elements (products), not on X», «the element is already on this
  storey», «an edit must be a JSON object …», «DIMENSION kind must be aligned, horizontal or vertical, not X».
- **Не сделано:** из ~350 сообщений ядра точный перевод есть у 46 (остальные получают слово по коду и английский текст); сообщения,
  которые видит только агент, остаются английскими. Подсветка и изоляция в 2D, слежение 3D-вида за файлом — по-прежнему нет.
- **Проверено автором патча:** тесты ядра (измерение; удаление стены; синхронность сообщений; все операции через сессию; проёмы)
  запущены на rustc 1.97 с `--ignore-rust-version` (крейт требует 1.99); `CoreMessagesTest` (JVM) проходит.
  **Не проверено:** Kotlin (`DxfCanvasView`, `Viewer3dActivity`, `GlSceneView`, `ApiActivity`, `MeasureBar`, `InboxActivity`,
  `MainActivity`) автор не собирал (нет Android SDK), их собирает CI; как это выглядит на экране, он не видел.

## 2026-12-09 — T24: язык интерфейса на всех экранах (для 1.3.1; версия и тег не менялись)

- **Замечание приёмки T23:** в 3D-виде IFC всегда английский язык, проверить сообщения на русском и китайском нельзя.
  Причина: выбранный в «Настройках» язык применял только `MainActivity` (`attachBaseContext`); `Viewer3dActivity`,
  `InboxActivity` и `ApiActivity` брали язык системы, а `DrawingEditor.message` читал `Locale.getDefault()`, который система
  могла сбросить при создании ресурсов другого экрана.
- **Исправление.** `AppLanguage` (чистый Kotlin: `localeFor`, `current`) и `AppLanguageContext` (`saved`, `save`, `wrap`);
  все четыре экрана вызывают `AppLanguageContext.wrap` из `attachBaseContext`. Сообщения ядра переводятся на язык, который
  получил последний созданный экран (`AppLanguage.current`). «Системный» язык берётся из `Resources.getSystem()`.
- **Не проверено:** Kotlin-часть для Android не собиралась (нет SDK); чисто языковая часть и `CoreMessages` проверены на JVM
  (`AppLanguageTest` 3). Как это выглядит на планшете, не видел.
- **Не делалось (замечания приёмки T23):** закрытие 3D-вида после возврата из списка недавних (причина не найдена, владелец
  просил подождать); кнопки «Настройки» и «Тексты» в нижней панели IFC-вида; перевод текстов IFC; вес линий.

## 2026-12-09 — T25: вес линий, перевод текстов IFC, «Настройки» и «Тексты» в IFC-виде (для 1.3.1; версия и тег не менялись)

Патч лежит поверх `main` с уже слитым T23 (PR #30); в него вошёл также T24, отдельно его применять не нужно.

- **Вес линий (замечание владельца: AutoCAD это всегда умел).** Ядро: в сцене чертежа у примитива появился необязательный ключ
  `lw` (эффективный вес в 1/100 мм: свой, а «по слою» и «по блоку» разрешены до числа; ключа нет, когда вес стандартный 0,25 мм) и
  у полилинии `gw` (её собственная ширина в единицах чертежа, если больше нуля). Операция `view` получила `lineweights: true`
  (по умолчанию выключено, картинка агента прежняя): линия рисуется шире на 1 пиксель за каждые 0,25 мм, от 1 до 8.
  Приложение: `DxfLine`, `DxfPolyline`, `DxfCircle`, `DxfArc` несут `lineWeight` (`DxfPolyline` ещё и `geomWidth`),
  `DxfCanvasView.paintFor` берёт ширину у `LineWeights` (чистый Kotlin): стандартный вес — прежние 2 px, вес вдвое больше —
  вдвое толще, нулевой — 1 px, не больше 14 px; от масштаба ширина не зависит. Кнопка «Вес линий» в панели «Вид» (включено,
  запоминается). Эталон `mep_sonsbeek_bg_water_gas_cv.json` обновлён: изменилась только контрольная сумма, потому что в этом DWG
  6471 примитив с нестандартным весом получил ключ `lw`; сумма сцены без `lw` совпала со старой.
- **Перевод текстов IFC.** `extract_texts` и `apply_texts` теперь отвечают и для IFC (`ifc_doc/ifc_text.rs`). Тексты: `Name`,
  `Description`, `ObjectType`, `LongName` всех объектов, типов, этажей и помещений и текстовые значения (`IfcLabel`, `IfcText`)
  одиночных свойств самого элемента; не берутся наборы стандартного каталога `Pset_*`/`Qto_*` (библиотека их не пишет), идентификаторы,
  имена наборов и свойств. Идентификатор текста — `<GlobalId>#<Атрибут>` или `<GlobalId>#prop:<набор>::<свойство>`, поэтому файл
  перевода подходит к модели снова. Применение — шаги истории (имена: пачками по 1000 правок; значения свойств: одна пачка через
  новое действие `set_prop_batch`, которое читает модель один раз; поштучный `set_prop` стоил ~90 мс на свойство в debug и
  делал бы перевод дома из 2000 свойств минутами). Ответ: `{applied, steps, unchanged, unknown, failed}`; `undo` столько раз,
  сколько `steps`, возвращает прежние тексты.
- **IFC-вид.** В нижней панели кнопки «Настройки» (язык, «Входящие», API для агентов, README, ссылки; README и ссылки вынесены в
  `AppInfoUi`, их используют оба экрана) и «Тексты» (достать тексты, загрузить и сохранить файл перевода, добавить язык, «Сохранить IFC (RU)»).
  Копия с переводом: тексты применяются к модели сессии, модель пишется в кеш, правка откатывается `undo`; на экране модель
  остаётся прежней. Смена языка в этом виде пересоздаёт экран и читает модель заново, поэтому при несохранённых правках
  спрашивает, как и выход. Строк текстов в панели не больше 300, файл перевода и копии содержат все.
- **Окно рисования.** Кнопка «Отмена» больше не обрезается («О…»): ряд кнопок получил ширину по содержимому (`DrawPanel.buildBar`).
- **Замкнутый контур без «Длины».** Так задумано: у замкнутой полилинии показываются «Периметр» и «Площадь» (как в команде
  AREA), у разомкнутой — «Длина». Не менялось.
- **Не сделано:** закрытие 3D-вида после возврата из списка недавних (причина не найдена); жёлтая подпись авторазмера
  перекрывает соседние; штриховка и перевод IFC на реальной тяжёлой модели не мерились; перевод текстов чертежа через `call`
  по-прежнему только через JNI приложения.
- **Побочный эффект:** «Сохранить IFC (RU)» пишет файл в кеш через `save` той же сессии, как и обычное сохранение; после
  отката сессия считает документ несохранённым, пока вы не сохраните его сами.
- **Проверено автором патча:** полный прогон тестов ядра на rustc 1.97 с `--ignore-rust-version` (крейт требует 1.99): 40 наборов, 289 прошли, 0 упали, 2 игнорируются по замыслу;
  JVM: `LineWeightsTest` 4, `TextTranslationsTest` 4, `ResourceStringsTest` 7, `AppLanguageTest` 3, `CoreMessagesTest` 7.
  **Не проверено:** Kotlin для Android не собирался (нет SDK): синтаксис проверен компилятором, типы `Viewer3dActivity`,
  `MainActivity`, `DxfCanvasView`, `AppInfoUi` — нет; как всё выглядит на экране, не видел; качество китайских строк.

## 2026-12-09 — T26: цвет и тип линии на холсте, «Файлы» в IFC-виде, перемещение пальцем, масштаб-уголок (для 1.3.1; версия и тег не менялись)

Патч лежит поверх `main` с уже слитыми T23 (PR #30) и T25 (PR #31).

- **Цвет и тип линии (замечание владельца: цвет менялся, а на экране не было видно; выбора типа линии не было).**
  Ядро: у примитива сцены чертежа появился необязательный ключ `lt` (шаблон типа линии в единицах чертежа: плюс — штрих,
  минус — пробел, ноль — точка; ключа нет у сплошной линии, «по слою» и «по блоку» разрешены до шаблона). Новая операция
  `linetypes` (`{drawing, standard}`) даёт список для выбора: типы чертежа и стандартные типы, которых в нём ещё нет, с
  шаблоном в единицах чертежа. `set_linetype`, `add_layer` и `set_layer_props` через `ensure_linetype` добавляют
  стандартный тип в чертёж при первом выборе (длины пересчитываются из миллиметров в единицы `$INSUNITS`); неизвестное
  имя — `bad_args`. Для IFC `linetypes` — `not_supported_for_format`. Эталон `mep_sonsbeek_bg_water_gas_cv.json` обновлён:
  изменилась только контрольная сумма из-за ключа `lt`.
  Приложение: `EntityColors.display` приводит цвет к читаемому на фоне холста (контраст не меньше 3 по WCAG), белый (по
  умолчанию) остаётся «по умолчанию»; `LinePattern` рисует шаблон с минимальным периодом 14 px, чтобы штрих не слипался;
  рамка выделения рисуется под примитивом. Окна выбора: `ColorPicker` (палитра ACI + свои цвета) и `LinetypePicker`
  (образцы линий), оба в «Правке».
- **IFC-вид: «Файлы».** В нижней панели кнопка «Файлы» (`PanelKind.FILES`): «Открыть файл» и недавние. Чертёж открывается на
  главном экране (`MainActivity` получает `EXTRA_OPEN_STORED`), модель IFC — в этом же виде (`openOther`); несохранённые правки
  защищает прежний `guardLeave`. «Сохранить» осталось только в «Правке» (дубля нет).
- **Перемещение пальцем и тапом.** Чертёж: режим перемещения (`MoveBar`): перетаскивание выбранного примитива с призраком и
  привязками, либо два тапа (откуда — куда); «Цифрами» открывает прежнюю форму с `dx`, `dy`, «Отмена» выходит без правки. IFC:
  элемент несут пальцем по горизонтальной плоскости через его центр (`OrbitCamera.hitHorizontalPlane` — обратная
  `project` на плоскости), либо тап — «поставить сюда»; сдвиг в метрах показывается живой плашкой, правка применяется при
  отпускании или при тапе; камера по-прежнему двумя пальцами. Призрака в 3D нет. Операции прежние: чертёж `move` (`dx`, `dy`
  в единицах чертежа), IFC `move` (`dx`, `dy`, `dz` в метрах, мировая система).
- **Масштаб-уголок.** `ScaleBar` (чистый Kotlin) подбирает «круглую» длину (1, 2, 5 × 10ⁿ) и единицу: мм ниже 1 см, см от 1 см
  до 1 м, м до 1 км, дальше км; единицы чертежа берутся из `units` сцены (`Unspecified` — подпись в единицах чертежа).
  Чертёж: уголок показывает, чему равны 1 и 2 клетки сетки; сетка теперь адаптивная (шаг «круглый», не меньше ~48 px) и
  привязана к началу мировых координат; пустой лист сохраняет прежнюю сетку 64 px. IFC: сетки нет, уголок показывает «круглые»
  длины 1× и 2× в точке цели камеры. Кнопка слева вверху показывает и прячет уголок; состояние общее для обоих экранов и
  запоминается (`ScaleCornerPrefs`).
- **IFC-вид теряет правки, выделение и камеру при возврате в приложение (замечание владельца, пункт 11 проверок).**
  Причина (по коду; на устройстве не воспроизводилось): тап по иконке приложения в панели задач запускает `MainActivity`
  (`singleTask`) заново, система закрывает 3D-вид над ней, его `onDestroy` закрывал сессию (правки пропадали), а
  `ViewerMemory` открывала новый вид с нуля (камера по умолчанию, выделения нет). Теперь вид, закрытый системой, «паркует»
  сессию (`ViewerMemory.park`: сессия остаётся открытой в ядре вместе с несохранёнными правками, плюс камера, выделенный
  элемент по GlobalId, положение ползунка сечения, признак несохранённых правок и ревизия), а вернувшийся вид забирает её
  (`takeParked`) и ставит всё на место. Припаркованная сессия, которую никто не взял (открыт другой файл, пользователь вышел,
  главный экран закрыт), закрывается (`ViewerMemory.releaser`). Свой выход пользователя (`leaveNow`, `openOther`) сессию не
  паркует. Камера хранится в мировых координатах (`CameraPose`), потому что центр модели после правки меняется. Если процесс
  убит системой, сессии больше нет: вид читает модель из файла, камера, выделение и сечение берутся из `savedInstanceState`,
  а баннер говорит, что несохранённые правки потеряны.
- **Камера и выделение после правки.** Раньше после каждой правки IFC-вид сбрасывал камеру на стартовую и снимал выделение
  (`applyEdited` вызывал `setModel`, а тот вписывал модель). Теперь камера остаётся (`setModel(.., keepView = true)`,
  `OrbitCamera.restore` держит её в пределах новой модели), выделенный элемент остаётся выделенным, если он не удалён. «Вся
  модель» после «показать»/«изолировать» по-прежнему вписывает вид. После копирования выделяется новая копия (`new_guid`).
  По умолчанию копия сдвинута на 1 м по X от оригинала и поэтому может лежать внутри дома или поверх оригинала.
- **Не сделано / ограничения:** закрытие IFC-вида после возврата из недавних (причина не найдена); жёлтая подпись авторазмера
  перекрывает соседние; в 3D-уголке принято, что единица модели — метр, и длина верна только в плоскости цели камеры
  (перспектива); у чертежей единицы 3D-содержимого не проверялись; перемещение в 3D без призрака.
- **Проверено автором патча:** полный прогон тестов ядра на rustc 1.97 с `--ignore-rust-version` (крейт требует 1.99): 41 набор,
  295 прошли, 0 упали, 2 игнорируются по замыслу; среди них новый `tests/line_types.rs` (6 тестов) и отказ `linetypes` для IFC в `ifc_ops.rs`.
  JVM: `LineWeightsTest` 4, `TextTranslationsTest` 4, `ResourceStringsTest` 7, `AppLanguageTest` 3, `CoreMessagesTest` 7,
  `ColorAndLinePatternTest` 11, `ScaleBarTest` 9, `OrbitCameraRayTest` 3, `OrbitCameraTest` 13, `ViewerMemoryTest` 10.
  `tools/sync_readme.py --check` и `tools/check_fdroid_metadata.py` проходят. Тест эталона `mep_sonsbeek_bg_water_gas_cv.json`
  обновлён и проходит.
  **Не проверено:** Kotlin для Android не собирался (нет SDK): синтаксис проверен компилятором, типы и вызовы в `Viewer3dActivity`,
  `MainActivity`, `DxfCanvasView`, `GlSceneView`, `ScaleCornerView`, `MoveBar`, `ColorPicker`, `LinetypePicker` — нет (проверит CI);
  вид на экране, жесты перемещения, уголок и «парковку» вида на планшете не видел; китайские строки; поведение при убитом
  процессе; что именно запускает заново главный экран на планшете (взято из прежнего наблюдения владельца).

## 2026-12-10 — Выпуск 1.3.1 (версия 11)

- `app/build.gradle.kts`: `versionName` 1.3.1, `versionCode` 11; `changelogs/11.txt` (en-US, ru-RU, zh-CN, до 500 знаков);
  `CHANGELOG.md` — раздел 1.3.1 (всё, что добавлено после 1.3.0: T22–T26); `docs/fdroid/com.sikkatu.sikkatucad.yml` приведён к
  1.3.1 / 11 (`commit: v1.3.1`); пример `GET /health` в `docs/API.md` показывает 1.3.1.
- Тег `v1.3.1` ставится сразу после мержа, по решению владельца (2026-12-10), до приёмки T26 на планшете: пункты 11–14 проверок
  пройдены, остальные (15–23) ещё нет. Код T26 для Android автор патча не собирал (нет SDK), его собирает CI. Ошибки приёмки
  исправляются в 1.3.2; тег `v1.3.1` не переставляется.
- F-Droid: повторная подача не раньше января 2027 (напоминание 2027-01-02); тег и рецепт к тому времени готовы.

## 2026-12-12 — С20, С21: ветка ci-evidence и закрепление версий (ТЗ SikkatuCAD 4)

Номера С14 и С15 из ТЗ 4 заняты этапами ТЗ 3, поэтому здесь С20 (ветка `ci-evidence`, в ТЗ 4 — С15) и С21 (версии
зависимостей, в ТЗ 4 — С14). Порядок как в ТЗ 4: сначала С20, чтобы прогоны С21 уже попали в `ci-evidence`.

- **С20.** `.github/ci-evidence.sh` — скрипт Sikkatu (`main`, коммит `eaa3beb`, blob `39603f8`) с одной правкой по решению
  владельца: коммиты в ветку `ci-evidence` делает `sikkatu <sikkatu@users.noreply.github.com>`, а не `github-actions[bot]`
  (blob `929bafc`); та же правка — патчем в Sikkatu, скрипты в двух репозиториях одинаковы. Пушит по-прежнему токен задачи. В
  `build-apk.yml`, `cadtool.yml` и `fdroid-check.yml` последняя задача `evidence` (копия задачи из `ci.yml` Sikkatu, `needs` —
  все остальные задачи workflow). `cadtool.yml` запускается и на пуш в `main` по путям `rust-bridge/**` и самого workflow;
  фильтр путей GitHub к тегам не применяет, теги `v*` идут как раньше. `build-apk.yml` не запускается на ветке `ci-evidence`
  (`"!ci-evidence"`), хотя пуши токеном задачи прогонов и так не запускают. Ветки на GitHub ещё нет: её создаст первый прогон.
- **С21.** В `rust-bridge/Cargo.toml` точно (`=`) закреплены только `acadrust` 0.5.5, `openbim-ifc` 0.42.0 и `jni` 0.21.1;
  `serde_json`, `miniz_oxide`, `earcutr`, `ttf-parser` — нижняя граница, равная прежней версии. `Cargo.lock` не изменился
  (`git diff` пуст; `cargo tree --locked --offline` проходит). `--locked` добавлен в три вызова `cargo` в `build-apk.yml`;
  во всех вызовах `cargo` в workflows он теперь есть. В шаге «Library without JNI» (`cadtool.yml`) — проверка, что новых точных
  закреплений нет; проверена и на нарушении (`earcutr = "=0.5.0"` — шаг падает).
- Прежнее решение «закреплять всё точно» (5f2aa72, выше) этим заменено: точность сборки приложения держит `Cargo.lock`.

## 2026-12-12 — Выпуск 1.3.2 (версия 12)

- По ТЗ SikkatuCAD 4 (С14 там, здесь С21): Sikkatu закрепляет `rev` ядра на выпусках, поэтому нужен тег с новыми
  требованиями к версиям; прогон `cadtool` на теге — запись о сборке без JNI на обеих машинах в `ci-evidence`.
- `app/build.gradle.kts`: `versionName` 1.3.2, `versionCode` 12; `changelogs/12.txt` (en-US 425, ru-RU 423, zh-CN 174 знака);
  `CHANGELOG.md` — раздел 1.3.2 (С10, С11, правка пустой модели, С20, С21); `docs/fdroid/com.sikkatu.sikkatucad.yml` приведён
  к 1.3.2 / 12 (`commit: v1.3.2`); пример паспорта в `docs/API.md` показывает 1.3.2.
- Тег `v1.3.2` ставится после мержа этого PR. Экран С11 (палитра, трасса касаниями, «Сеть», «Проверить сети») на планшете
  ещё не принят; ошибки приёмки исправляются в следующем выпуске, тег не переставляется.

## 2026-12-12 — С18.1–18.4 и 18.9: API для агентов (ТЗ SikkatuCAD 3, раздел 11)

- **18.1. Отказ с подсказкой.** Новый модуль `rust-bridge/src/refusal.rs`: `Refusal::new(code, reason, msg).param(..)
  .fix(..).details(..)`. Ошибка ядра по-прежнему `(code, msg)`; поля `reason`, `param`, `fix` (до трёх запросов),
  `details` едут в конце `msg` после разделителя U+001E и разбираются при записи ответа (`api_global::error_object`, им
  же пользуется `cb_call` приложения), так что ни один ответ разделителя не содержит. Коды и HTTP-статусы прежние.
  Причины сейчас: `opening_out_of_wall`, `wall_too_low`, `opening_overlap`, `target_not_found`, `not_a_guid`,
  `param_missing`, `param_not_number`, `param_not_positive`, `port_taken`, `run_u_turn`, `run_points`,
  `format_read_only`, `model_wipe`, `bad_request_id`, `request_id_reused` (таблица в `API.md`). Остальные отказы пока без
  `reason` — добавляются по мере этапов.
- **Новое правило для проёмов** (заодно С15.1 в части `wall_too_low`): `add_door`, `add_window`, `add_opening` раньше
  ставили проём где угодно, даже за концом стены. Теперь проём должен лежать в стене по оси, его верх — под верхом стены по
  всей ширине (верх стены — верхняя оболочка её тела в плоскости стены, так что щипец считается в каждой точке), и он не
  должен перекрывать другие проёмы стены. Отказ называет числа и даёт ту же правку в ближайшем месте (поиск шагом 5 мм) или
  с высотой, которая помещается. Стена без тела, которое строится, не проверяется. `slide` и `resize_opening` получили
  `reason` у прежних трёх отказов (тексты те же).
- **18.2. `dry_run`** у `edit`, `edit_batch` и `apply_texts` (IFC): правка делается на модели сессии с копией истории и
  проверки, ответ строится полностью, затем модель возвращается копией, снятой до правки (у копии та же ревизия
  библиотеки, поэтому история `undo`/`redo` остаётся годной), кэши мешей возвращаются без пересчёта. `rev`, история,
  журнал паспорта не меняются; шаг, который можно было повторить (`redo`), остаётся. Чертёж — копией документа. `check`
  (`true`, `"mep_check"` или список) добавляет `checks.mep_check` — счётчики после правки и `new`, находки, которых до
  правки не было; работает и без `dry_run`. Копия модели на время пробы удваивает память под модель.
- **18.3. `model_wipe`.** Правка или пакет, после которых в IFC-модели не осталось ни одного элемента (`IfcElement` без
  `IfcFeatureElement`) или ни одного этажа, хотя были, откатываются с отказом; `allow_empty: true` пропускает. Экран
  приложения (`IfcEditor.edit`) передаёт `allow_empty: true`: человек удаляет намеренно, у него есть «Отмена».
- **18.4. `request_id`** у `edit` и `edit_batch`: последние 100 ответов сессии; повтор отдаёт сохранённый ответ с
  `replayed: true`, правка не повторяется. Тот же `request_id` с другим запросом — `request_id_reused`. Отказы и пробные
  прогоны не сохраняются.
- **18.9.** `docs/AGENT.md`, операция `guide` (без файла и сессии) отдаёт его текст (`include_str!`).
- `CoreMessages.kt`: 5 правил для новых сообщений о проёмах (ru, zh). Проверки `CoreMessagesTest` и `messages_sync`
  повторены скриптом: 57 правил, расхождений нет.
- **Проверено.** Rust, debug, `cargo test --features cli --no-default-features`: полный прогон до С18 — 36 наборов, все
  зелёные; после — новые `tests/api_agent.rs` (10 тестов: числа в `msg` у отказов `opening_out_of_wall`, `wall_too_low`,
  `opening_overlap`, `port_taken`, `run_u_turn`, `fix` из отказа срабатывает; `dry_run` не меняет `rev`, историю, `redo` и
  тело файла побайтно; `model_wipe`; повтор `request_id` не делает вторую стену; `guide`), `api_global` (16), `lib` (78, из
  них 2 новых в `refusal.rs`), `messages_sync` зелёные. `cargo check --features cli --all-targets` с JNI чистый (одно старое
  предупреждение в `tests/ifc_texts.rs`). Kotlin (одна строка в `IfcEditor.kt` и правила `CoreMessages.kt`) не собирался.
- **Не сделано из С18:** 18.5 (`summary`, `bytes`, обрезка ответа), 18.6 (размеры строкой), 18.7 (токен только на
  чтение — нужна правка экрана настроек API), 18.8 (`build`), 18.10 (MCP — решение владельца).

## 2026-12-12 — С12: правка сетей (ТЗ SikkatuCAD 3, раздел 5)

- **12.1. Сеть идёт за сдвигом** (`move`, `rotate` с `drag_runs: true`; экран передаёт его всегда — `IfcEditor.edit`).
  Модуль `rust-bridge/src/ifc_doc/ifc_network.rs`. Связи — из `IfcRelConnectsPorts`. Оборудование и фитинги жёсткие,
  прямой участок растягивается по оси на том конце, куда пришёл сдвиг, и передаёт дальше только поперечную часть. Где
  сдвиг приходит двумя путями (кольцо), жёсткий элемент получает положение, которое удовлетворяет обоим: часть, пришедшая
  через дальний конец участка, вдоль его оси не обязательна (решение наименьших квадратов; «среднее» ТЗ в этом смысле), не
  больше 8 приходов на порт. Участок короче 1 мм удаляется, соседи соединяются; вывернутый — отказ `run_too_short`; стык,
  оставшийся открытым больше 5 мм, — отказ `run_follow_failed`, модель не меняется. Растягиваются только участки из одного
  своего `IfcExtrudedAreaSolid` вдоль локальной Z с портами на концах (как пишет `add_run`); чужие двигаются целиком.
  Уклон сохраняется по построению (участок только сдвигается поперёк себя или меняет длину), поэтому `slope_lost` не
  возникает и не сделан.
- **Найдена и исправлена ошибка `move`** (была до этого этапа): `read_axis3` без `RefDirection` при горизонтальной оси Z
  брал (0, 0, 1), а библиотека геометрии и сам `place` при записи — (1, 0, 0). Второй сдвиг элемента с горизонтальной Z и
  X = (1, 0, 0) (отвод, участок вдоль Y) поворачивал его. Теперь как в библиотеке: (1, 0, 0), а при Z вдоль X — (0, 0, 1).
  Тест кольца (три сдвига подряд) это ловил.
- **12.2. `split_run`**: участок режется, между половинами — тройник `JUNCTION` (порты `Run in`, `Run out`, `Branch`), ножка
  = половина размера + 50 мм (не меньше половины ветки + 20 мм), ветка по умолчанию горизонтально влево, угол 90°
  (`tee_angles` от владельца ещё нет). Половины сохраняют соединения, этаж, системы и `SKT_Mep.Run`. Ближе к концу, чем
  ножка, — `tee_too_close_to_end`. Тройник сам при прокладке по телу участка и крестовина (`cross`, `run_crossing`) — не
  сделаны.
- **12.3. `delete` с `heal: true`**: два освободившихся конца на одной прямой лицом друг к другу и одного размера
  соединяются прямым участком; иначе `heal: {done: false, why}`.
- **12.4. `port_at {x, y, z, tol?, free?}`** — ядро. Предпросмотр трассы на экране (линия, маркер, `dry_run` на каждую точку,
  замер времени на планшете) — не сделан: это Kotlin `GlSceneView`, без сборки здесь не проверить.
- **12.5.** `clone` уже копирует порты (`CopyProduct` переносит вложенные порты с размерами, без соединений) — закреплено
  тестом.
- **12.6.** Папка с `folder.json` и `"source": "sikkatu"`: первая правка сессии, создающая элемент, отвечает
  `sikkatu_notice`; экран показывает баннер `ifc_done_sikkatu` (ru, en, zh). Правка не запрещается.
- **12.10. Совместимость портов** — одна функция `port_fit` для `connect`, концов `add_run` и `mep_check`: `match`,
  `adapter`, `incompatible` (`port_kind_mismatch`, `system_mismatch`), `unknown`. `add_run` с `auto_adapter: true` ставит
  переход `TRANSITION` (конус ~15° на сторону, не короче 50 мм) между круглым портом и круглой трассой другого размера;
  без флага — `adapter_needed` в ответе. Трасса от порта `SINK` разворачивает свои порты (поток к нему). `mep_check`:
  новые коды `system_mismatch`, `port_kind_mismatch` (ошибки), `port_size_unknown` (сведения). У прямоугольных портов
  размер не пишется, поэтому для коробов вердикт `unknown`.
- **Не сделано из С12:** 12.4 (экран), 12.7 (точная длина и шаг назад), 12.8 (`run_directions`), 12.9 («+» у портов),
  12.11 (углы отводов — нужны `bend_angles` и `max_joint_deflection` владельца), 12.12 (трасса по стене — нужен
  `wall_clearance`), 12.13 (установка на стену, потолок, предмет). По решению 11 пары моделей «испорчено — исправлено» в
  `tests/fixtures/` для новых кодов `mep_check` не положены: коды проверяются моделями, которые тест строит через API;
  `port_kind_mismatch` и `system_mismatch` через API создать нельзя (`connect` их не допускает) — нужна пара файлов.
- `CoreMessages.kt`: 6 правил для отказов С12. Проверки `CoreMessagesTest` и `messages_sync` повторены скриптом: 63 правила,
  расхождений нет.
- **Проверено.** `tests/ifc_network.rs` (12 тестов): копия с портами; тройник в середине и трасса от ветки; разрез участка
  между двумя насосами сохраняет сеть; удалённый тройник заживает, отвод — нет; совместимость (`system_mismatch`,
  `port_kind_mismatch` по потоку и по виду, переход 110 → 50 ставится сам); `port_at`; сдвиг вдоль оси удлиняет только
  первый участок; сдвиг поперёк переносит участок и отвод, следующий удлиняется, `undo` возвращает; кольцо из 5 участков и
  4 отводов через насос проходит три сдвига подряд без разрывов; поворот, который сеть не может повторить, — отказ с прежним
  `rev`; вывернутый участок — отказ, сжатый в ноль — удалён; уведомление SIKKATU один раз за сессию.

## 2026-12-13 — Призрак и живые числа, полоса инструментов «Правки», светлые списки, своя модель сохраняется

- **Светлые списки.** Все списки на тёмных окнах идут через `CadUi.DarkList` (`dialogItems`, `dialogChoices`, `choiceBox`):
  текст светлый задаётся явно, а не берётся из светлой темы. `DarkListsTest` ищет в исходниках `setItems`,
  `setMultiChoiceItems`, `setSingleChoiceItems` с массивом, `ArrayAdapter` и `android.R.layout` вне `CadUi`, `Spinner` без
  `choiceBox` и падает на них.
- **Призрак в 3D.** Режимы шейдера 3 и 4: рисуется только элемент `uGhost`, повёрнутый на `uRot` вокруг `uPivot` и сдвинутый на
  `uOffset`, цветом `uGhostColor` в два прохода (без теста глубины 0.16, с ним 0.42). Копия с числом — до 50 призраков.
  То, чего в модели ещё нет (ставимый элемент, трасса), — `PreviewShapes` (коробка, участок, метка, линия; чистый Kotlin,
  `PreviewShapesTest`) в отдельных буферах с id `0x7FFFFFF0` тем же цветом (`GlSceneView.setPreview`).
- **Живая карточка** `LivePanel`: поля с числами в реальном времени и ввод, шаги, «Применить» / «Отмена». В 3D: перемещение
  (X, Y, Z места и сдвиг), копия (сдвиг, число), поворот (угол, ось — тапом), постановка элемента (X, Y, Z основания, поворот;
  `add_preset` / `add_element` с `at`, `elevation`, `rotation`), трасса (X, Y следующей точки, число точек, длины; тап —
  точка через `MoveListener.onPlaneTap`; `add_run` как раньше). В чертеже: сдвиг X, Y и расстояние; призрак остаётся на
  месте после отпускания (`DxfCanvasView.setMoveShift`), перетаскивания складываются, `move` пишется одним шагом по
  «Применить». `MoveBar` удалён. В 3D до «Применить» ничего не пишется; для перемещения `get` отдаёт
  `placement {origin, angle}` продукта.
- **Полоса инструментов справа** (`EditDockPrefs`, ключ `edit_tools_docked`): те же `editTools()`, что и в панели, иконками с
  подсказками (`CadUi.iconButton`); кнопка «Правка» её показывает и прячет.
- **Своя модель** (сделана «Новой 3D-моделью», лежит в папке чертежей приложения) пишется в свой файл после каждой правки,
  в `onStop` и при выходе; сохранения идут по очереди, `dirty` снимает только последнее.
- Из С12 закрыт экранный предпросмотр трассы из 12.4 (без `dry_run` на каждую точку: точки привязываются при «Готово», как
  прежде).

## 2026-12-13 — Остаток ТЗ SikkatuCAD 3 без С14: С18.5–18.7, С15.2, С16 (часть), С17, С13.3, С12.9

- **С18.5.** `summary` (этажи с элементами по классам, системы, `mep_check` и `model_check` по кодам, файл); у каждого
  ответа `bytes`; ответ HTTP и Intent больше 256 КБ режется на страницы (`truncated`, `shown`, `next` с `page_field` и
  `page_offset`), `max_reply_bytes` в запросе меняет предел, 0 снимает. Замер `scene` (как печатает cadtool, с отступами):
  FZK-Haus 39 КБ, Duplex MEP 392 КБ, Clinic HVAC 1,6 МБ; `find IfcElement` — 13 КБ, 156 КБ, 632 КБ. Предел 256 КБ: дом
  целиком, большие модели страницами. Ответ без списка (дерево `tree`) приходит целиком с `over_limit: true`.
- **С18.6.** `lengths.rs`: одна функция `parse_length` (мм, см, дм, м, км, дюймы, футы; по-русски и по-китайски; запятая
  и точка). Применяется в `run_op` к запросу модели IFC по именам ключей длины (`LENGTH_KEYS`), до разбора действий.
  Чертёж не трогается: его длины в единицах чертежа. Старый тест `api_agent` ждал отказа на `"3m"`: теперь это 3 м,
  отказ проверяется на `"high"` (не число) и `"3 parrots"` (`param_not_length`).
- **С18.7.** `WRITE_OPS` рядом с `API_OPS`, `op_access`; `call_access(.., read_only)`, C ABI `cb_api_call_read`, JNI
  `cbApiRead`. Токен на чтение — в `ApiSettings` (`makeReadToken`, `revokeReadToken`), роутер различает два токена
  (`Access.READ`): вызовы идут в `callRead`, `PUT`/`DELETE` файлов — 403. `edit` с `dry_run: true` на чтение разрешён.
- **С15.2.** `ifc_door.rs`: таблица из 14 видов ↔ `IfcDoorTypeOperationEnum`; `add_door {kind, kind_name}` пишет
  `OperationType` (и `UserDefinedOperationType`), допустимость — по схеме библиотеки; `get` двери отдаёт `door`; таблица —
  в `palette.door_kinds`. IFC2X3 — отказ `door_kind_ifc2x3`. В тип двери не пишется: `add_door` типа не создаёт.
- **С16 (часть).** `ifc_check.rs`, `model_check {storey?, codes?}`: `wall_crossing`, `wall_end_short`, `wall_nearly_aligned`,
  `opening_overlap`, `element_overlap`, `duplicate_element`, `storey_empty`, `derived_orphan`, `run_through_host`. Стена
  судится по коробке тела (длинная сторона в плане — ось), так что стены любых программ. Наложение мебели и оборудования —
  по повёрнутым коробкам (разделяющие оси — 6 граней, точно для поворота вокруг вертикали). `edit` с `check: ["model_check"]`
  отвечает новыми находками (по коду и GUID-ам). Коды помещений, дверей и лестниц (`space_*`, `no_entrance`,
  `door_blocked`, `stair_*`, `wall_layers_mismatch`) — с С14 и С15. Пары «испорчено — исправлено» по решению 11 строит
  `tests/model_check.rs` через API (как в С12); `opening_overlap` испорчен двумя отверстиями под соседние трубы
  (`add_opening` пересекающийся проём не даёт), исправлен `merge`.
- **Замер `model_check`** (release, x86_64, 2 ядра, без открытия файла): FZK-Haus 0,11 с — находок 0; Duplex MEP 2,55 с —
  2 `element_overlap` (в модели только инженерия). `penetrations`: FZK 0,01 с, Duplex MEP 0,17 с, проходок 0 (в Duplex MEP
  нет стен). Ложных `error` на FZK нет.
- **С17.** `ifc_penetration.rs`: проход — где ось участка входит в замкнутое тело стены или плиты и выходит (луч —
  треугольник, чётность для начала внутри); нормаль хозяина — тонкая сторона его коробки. Размер отверстия — наружный размер
  + 2 × `clearance`, у наклонной трубы удлиняется на наклон; круг для круглой прямо, иначе прямоугольник. `clearance`
  обязателен (`clearance_not_set`): в палитре `penetration_clearance` нет, значение не придумывается; экран показывает
  0,02 м в форме, человек его видит и меняет. Проём производный (`SKT_Auto`: `Source`, `From`, `Clearance`, `Shape`,
  размер); после любой правки `follow` пересоздаёт проёмы участков из `changed` и удаляет проёмы удалённых — в том же
  шаге истории (`undo` возвращает и сдвиг, и прежний проём). Проём ставится относительно размещения хозяина и едет с ним.
  Таблица: стена — `along`/`height` в осях стены от её начала и низа, «вид слева»; плита — `x`, `y` этажа. Формат
  таблицы с SIKKATU не согласован (ТЗ 17.4), гильза (17.3) не делалась — решения владельца.
- **С13.3.** `palette_add {file}`: свой файл палитры того же формата; каждый элемент проверяется той же функцией
  `problems`, что и встроенные в тесте `the_palette_speaks_ifc4`; ошибка — отказ всего файла с перечнем. Приложение хранит
  файл как `palette.user.json` и добавляет его при первом чтении палитры.
- **С12.9.** У выбранного элемента со свободными портами — маркеры перед каждым портом (слой маркеров в `GlSceneView`, касание
  в 32 dp); касание начинает трассу от порта: трасса палитры того же вида и системы, диаметр порта, высота порта. Не
  сделано: скрывать маркер, если от порта не строится ни один участок (нужен `dry_run` на порт).
- **Проверено у меня.** `cargo test` целиком: 49 наборов, 369 тестов, 0 упавших, 2 пропущено; новые наборы
  `tests/model_check.rs` (10), `tests/api_reading.rs` (8), модульные тесты `lengths`, `ifc_door`, `ifc_penetration`.
  Kotlin `app/src/main` собирается против android.jar 34 (androidx — заглушки), 232 JVM-теста зелёные (новые
  `ApiReadTokenTest`, `DoorKindsTest`). Экран на планшете не запускался.

## 2026-12-13 — С14 (стены, слои, помещения, «Сведения») и принятые решения по проёмам для трасс

Решения владельца после С17 приняты как предложено (ответы — по правилам SIKKATU); всё — одним коммитом.

- **Палитра, `systems`.** На каждый тип системы: углы отводов и тройников, допустимый излом в раструбе, отступ от стены,
  зазор проходки (`penetration_clearance` 0,02 м), гильза, вид проёма и `source` у каждого числа. Канализация и дренаж —
  отводы 15/30/45/67,5/87,5°, излом 2° (Wavin AS+, EN ISO 1451-1); вода — пара труб 50 мм, пересечение 30 мм; хладон —
  пара в одном проёме (`bundle`), рефнеты, отвод ветки 0,5 м и наклон 10°; воздух и кабель — без гильзы. `openings`:
  300 мм до окна, двери и торца стены, 2d между проёмами (правило SIKKATU; партнёр сверяет по СП 40-108). `add_penetrations` без
  `clearance` берёт зазор системы; `clearance_not_set` остаётся только для участка без системы в палитре.
- **`SKT_MepOpening`** (`Kind`, `For`, `Sleeve`, `Locked`) вместо `Pset_SKT_MepOpening`, как было у SIKKATU: приставка `Pset_`
  зарезервирована buildingSMART, библиотека такие свои наборы не пишет. `Kind` — как в `mep_openings.csv`; труба через
  плиту — `riser`.
- **`merge_gap: "2d"`** (по умолчанию при `merge: true`): зазор между краями меньше удвоенного большего размера. Пара хладона
  сливается всегда.
- **`penetration_table`** — колонки `mep_openings.csv` SIKKATU (18 штук, целые мм, разделитель — запятая): `offset_mm` от
  начала линии стены (`Axis`; у стены без оси — от начала коробки), `axis_z_mm` от пола этажа, у плиты `x_mm`/`y_mm` от
  начала этажа. Старые поля `side`/`along`/`height` ушли; экран сохраняет CSV как раньше.
- **`model_check`**: `penetration_edge`, `penetration_spacing`, `wall_layers_mismatch`, `space_no_slab`, `no_entrance`,
  `space_unreachable`, `door_blocked` (`door_approach` 0,9 м; `wheelchair` — 1,5 × 1,5 с обеих сторон: сторону открывания
  не все программы пишут, по СП 59 с толкающей стороны хватило бы 1,2). У находки — ещё `message` и `ids` (имена отчёта
  HarnessBIM). `space_no_slab` молчит, если плит в модели нет вовсе (Duplex и Clinic — только инженерия: иначе 42 и 262
  ложных находки).
- **С14.1, стыки** (`ifc_walls.rs`). Стена SikkatuCAD: `Axis` (полилиния), тело — `IfcArbitraryClosedProfileDef`,
  `SKT_Wall {Thickness, Height, Justify, Offset}`. После правки, задевшей такие стены, в том же шаге: конец в 80 мм от
  конца или линии соседа переезжает на неё (`place_delta` + длина оси), углы — по пересечению граней (дальше 10 полутолщин
  или параллельно — встык), конец в середину соседа — до его грани; профиль тела меняется только если изменился;
  `IfcRelConnectsPathElements` (`ATSTART`/`ATEND`, у Т — `ATPATH` у главной). Стены других программ не перестраиваются.
  Пересечение серединами не режется, а называется (`crossing`); резать — `split_wall` (проём на месте разреза —
  `opening_at_split`; проёмы второй половины переходят к ней, материал общий).
- **С14.2.** `layers` или `type` палитры: `IfcMaterialLayerSet` + `Usage` (`AXIS2`, `POSITIVE`,
  `OffsetFromReferenceLine`), слои от правой грани к левой. `justify`: `axis`, `left` (тело справа от линии), `right`.
  По замечанию владельца (панели завода бывают разной толщины, фасады и утеплители разные) типы палитры — только
  отправные точки: на экране слои типа открываются в миллиметрах и правятся до постройки стены, материал выбирается из
  списка палитры (`materials`, 23 материала с названиями на трёх языках) или вписывается любой. Свой тип сохраняется в
  `palette.user.json` (`wall_types`; файл только с типами `palette_add` принимает). `set_wall_layers` меняет конструкцию
  готовой стены: старый набор слоёв уходит (общий с другой стеной остаётся ей), тело и стыки — в том же шаге, проёмы
  для трасс в ней пересоздаются под новую толщину (`resized` в ответе читает `ifc_penetration::follow`). Слой
  вентилируемого зазора пишет `IsVentilated`.
- **`slope_deg` таблицы проёмов** — уклон прохода, как у SIKKATU: в стене — от горизонтали, в плите — от вертикали
  (было — угол к нормали хозяина, куда входил и поворот в плане).
- **С14.4, помещения** (`ifc_spaces.rs`, `i_overlay` 9.2.1, целые мм). Граф средних линий: разрезы в
  пересечениях и где конец стоит на линии (у стен чужих программ допуск — полтолщины + 80 мм: их коробка кончается у грани
  соседа). Грани обходом с наименьшим поворотом, внешняя отбрасывается; грань минус следы стен (только близкие по рамке).
  Высота — от верха плиты пола до низа плиты над, иначе до верха стен. Точка подписи — самая удалённая от краёв (сетка с
  уточнением до 1 см). `add_spaces`: `IfcSpace` как часть этажа (`IfcRelAggregates`), производные; после правки стен
  этажа — заново в том же шаге: сначала слияния (две старые в одной — GUID большей, `merged`), потом «та же» (IoU ≥ 0,9
  или большая часть каждой в другой). Чужие помещения — `spaces_exist`, `adopt` — по IoU ≥ 0,9. `add_boundary` —
  `IfcVirtualElement` с осью (стена нулевой толщины).
- **С14.6.** `quick_report {guid}`: стена, помещение, плита, участок трассы (трасса целиком через `trace`). Объём — по
  замкнутой сетке тела.
- **Стоимость хуков.** Правка, не задевшая стен, ничего не сеткует и помещений не читает; состояние «до» снимается только
  для `delete` и `retype`.
- **Замеры** (release, x86_64, 2 ядра). FZK-Haus: `spaces_detect` первого этажа — 4 помещения, три совпадают с его
  `IfcSpace` до 0,001 м² (Schlafzimmer 22,07, Bad 12,50, Buero 12,985), четвёртое — Wohnen + Küche + Flur (открытая
  планировка, стен между ними нет). `model_check` с открытием: FZK 0,30 с (новые коды +0,05), Duplex MEP 4,1 с (новые
  коды — меньше 0,1 с сверх открытия 1,0), Clinic 5,3 с; находок на FZK 0. Сетка 10 × 10 комнат (220 стен):
  `spaces_detect` 0,53 с, `add_spaces` 0,75 с, сдвиг одной стены со стыками и 100 помещениями 0,73 с (тест
  `timing_of_rooms_on_a_storey_of_220_walls`, `--ignored`).
- **Экран.** Форма стены: тип стены из палитры, линия построения; «Помещения» (этаж; если есть чужие — вопрос «принять»);
  «Граница помещения»; «Сведения» и «Разрезать стену» у выбранного; «Проверить модель» спрашивает зону перед дверями и
  режим коляски; в «Проёмах для трасс» зазор пустой (из палитры), «2d» по умолчанию. Строки en/ru/zh, четыре значка.
- **Не сделано в этом патче** (сказано владельцу): связанное перемещение стен 14.3, плита и покрытие по помещению 14.5,
  копия этажа 14.7, цветные полосы слоёв в разрезе, лестницы С15.3–15.5 с пресетами норм стран, сборка 18.8.

## 2026-12-13 — остаток ТЗ 3 одним патчем: гильзы и листы для завода, стандартные наборы, письменности, сети, стены, лестницы, сборка, замечания

- **Шрифт** (`font.rs`). Встроены DejaVu Sans целиком и Noto Sans Thai (OFL); остальные письменности берутся из
  шрифтов устройства (`/system/fonts` и подобные, `SIKKATU_FONT_DIRS`), выбор по письменности (`unicode-script`),
  строка формируется `rustybuzz` (лигатуры, тайские знаки над согласной, арабские соединения, кернинг, RTL).
- **Стандартные наборы** (С13). Определения наборов IFC2X3, IFC4, IFC4X3 — сжатый JSON в `assets`, без описаний.
  `standard_sets`, запись `set_prop` по определению, базовые количества стен, плит, помещений, `IsExternal`, размеры
  участков и портов в наборах стандарта. Экран: «+» у набора стандарта — свойство из списка, значения из списка.
- **Гильзы** (С17.3). Палитра `sleeves`: ПВХ-U по TIS 17 (มอก. 17, табл. 2: наружный диаметр и стенка), классы 5,
  8.5 (по умолчанию), 13.5; `gap_min` 5 мм (СП 40-108), `slab_above` 20 мм (СНиП 3.05.01-85 п. 2.8; с 2026-12-25 — 30 мм от чистого пола, СП 73.13330.2016 п. 6.1.14). Отверстие —
  наружный диаметр гильзы; гильза — `IfcBuildingElementProxy` `SLEEVE` в проёме (`IfcRelFillsElement`), полый круг
  по толщине хозяина, материал, `SKT_Sleeve`. Пара хладона — одна гильза вокруг обеих труб. Слияние по `2d` разных
  труб даёт проём без гильз (прямоугольник по проёмам каждой без гильзы). Столбцы CSV добавлены в конец (согласовано
  с SIKKATU).
- **Листы стен** (`wall_elevations`, `wall_sheets`, `src/wall_sheet.rs`). Вид справа от оси (снаружи у наружной
  стены, ось наружных стен идёт против часовой). Марки на весь чертёж; у каждого размера блок `*D…` (`dim_build::add_blocks`):
  ezdxf `recover` — 0 ошибок, 0 исправлений; отрисовка ezdxf+matplotlib совпадает со своей. Стиль текста — Tahoma.
- **С12.7, 12.8, 12.11.** Проверка поворотов по `bend_angles`/`max_joint_deflection` (`bend_angle_not_available` с
  двумя ближайшими углами), `run_directions` (без сессии; экран зовёт его с вертикальным лучом через палец на плане),
  поле «Длина» и «Убрать точку» по касанию. Черновик трассы и так не пишет в историю до «Готово».
- **С12.12, 12.13.** `add_run {wall}`, `add_preset {host, at, mount}`, `mount` у пресетов палитры (17 штук);
  следование за хозяином — общий снимок до правки и `drag_many` сети после (`ifc_mount.rs`).
- **С14.3** `drag_joined` (экран передаёт всегда), **С14.5** `add_slab {space}`, `add_covering`, **С14.7**
  `duplicate_storey`.
- **С15.3–15.5** (`ifc_stairs.rs`). Пресеты норм в палитре (`stair_norms`): Таиланд — กฎกระทรวง ฉบับที่ 55 ข้อ 23
  (ширина ≥ 0,80, подъём ≤ 0,20, проступь ≥ 0,22, марш ≤ 3 м), просвет 1,90 (ข้อบัญญัติ กทม. 2544 ข้อ 38); Россия —
  СП 54 (внутриквартирные: ширина ≥ 0,9, уклон ≤ 1:1,25), СП 1.13130 п. 4.4.2 (подъём ≤ 0,22, проступь ≥ 0,25),
  просвет 2,0. `opening_gap`, `walking_line`, `max_riser_spread`, `target_going` — предложены, не норма. Тела лестниц
  — ступени коробками (сплошные), числа — в `SKT_Stair` и `Pset_StairCommon`. Просвет считается лучом вверх до
  первой плиты, балки, марша, воздуховода, кровли, покрытия, сквозь их проёмы (тела библиотеки — без вычитания проёмов).
- **С16**: `space_not_closed`, `stair_headroom`, `stair_arrival_blocked` (19 кодов).
- **С18.8** `build` (`ifc_build.rs`): каждый пункт — обычное действие под своим `Inverse::record`, неудачный откатывается
  один.
- **С19** (`src/notes.rs`): BCF 2.1 своим zip (`miniz_oxide` + `crc32fast`, оба уже были в графе сборки) и простым
  разбором XML; чужие файлы темы сохраняются как есть.
- **Не сделано** (сказано владельцу): полосы слоёв цветом материала в разрезе (14.2); снимок в замечании и значки
  замечаний в 3D (список и подсветка есть); `payload_file` у `build`; проверка `.bcf` сторонней BIM-программой (здесь
  её нет); предпросмотр трассы `dry_run` на каждую точку и замер на планшете (12.4); скрытие «+» у порта, от которого
  трасса не строится (12.9); забежные ступени (не в этом этапе по ТЗ).
- **Проверено у меня.** Новые наборы `tests/ifc_sleeve.rs` (5), `tests/ifc_mount.rs` (5), `tests/ifc_stairs.rs` (4),
  `tests/ifc_standard.rs` (3); добавлены тесты в `ifc_walls.rs`, `model_check.rs`, `api_agent.rs`, `api_global.rs`,
  модульные в `font.rs`, `ifc_sleeve.rs`, `notes.rs`. Kotlin собирается, JVM-тесты зелёные. Экран на планшете не
  запускался.

## 2026-12-14 — числа лестниц по источникам, недоделанное из ТЗ 3

- **Прогон tz3-final** был красным (`mergeDebugResources`: строка `ifc_f_outline` дважды). Кодер переименовал новую в
  `ifc_f_outline_pick` (48389a2), так и оставлено. Мой прогон Kotlin собирает R без aapt и дубль не видел; теперь он
  сначала ищет одинаковые имена ресурсов в каждой локали.
- **Числа лестниц — по источникам.** Проступь — по правилу шага `2r + g` = 600–640 мм (630 — цель; Блондель,
  Нойферт, учебники: средний шаг 600–640 мм): наименьшее число подъёмов не выше `max_riser`, при котором проступь
  укладывается в правило, `min_going` и уклон. Россия, этаж 3 м: 14 и 15 подъёмов проступи в правиле не дают, поэтому
  16 по 187,5 мм и проступь 255 мм; Таиланд: 15 по 200 мм, проступь 230 мм. Разброс подъёмов в марше — 9,5 мм
  (IRC R311.7.5.1; в СП и тайском законе числа нет). Линия хода — 305 мм от внутреннего края поворота (IRC). Проём в
  плите над лестницей — по норме: каждая проступь, над носком которой до низа плиты меньше `min_headroom`, и выход;
  ширина — марш; без норм — весь план. «Предложенных» чисел в `stair_norms` больше нет.
- **Сделано из недоделанного (все пункты в ТЗ 3 есть):** `payload_file` у `build` (18.8); снимок вида в замечании и
  значки замечаний в 3D (С19: касание подсвечивает элементы и показывает текст); проверка трассы ядром (`dry_run`)
  после каждой точки с причиной отказа и временем ответа в карточке (12.4; время замерить на планшете); «+» не
  рисуется у порта, от которого 0,3 м трассы ядро не прокладывает или прокладывает сквозь стену (12.9); полосы слоёв
  в разрезе (14.2) в отрисовке ядра (`view {section}`, картинка «как видит агент»), с подрезкой по сопряжению.
- **Осталось:** полосы слоёв в живом 3D-разрезе экрана (шейдер GL); проверка `.bcf` сторонней BIM-программой
  (установить здесь библиотеку BCF не дали).

## 2026-12-14 (2) — полосы слоёв в 3D экрана, проверка BCF

- **Полосы слоёв в живом разрезе экрана (14.2).** Ядро отдаёт полосы операцией чтения `section_bands` (те же, что
  рисует `view {section}`: нормаль, границы слоёв вдоль неё, цвета). Приложение после каждой загрузки и правки модели
  берёт их и кладёт в текстуру RGBA32F (`SectionBands.kt`): на элемент 9 текселей по номеру его изображения — заголовок
  `(nx, ny, первая граница, число слоёв)` и по слою `(дальняя граница, r, g, b)`, границы от центра модели, как
  вершины. Фрагментный шейдер для крышки разреза (задняя грань замкнутого тела под плоскостью) переносит точку по лучу
  глаза на плоскость разреза — так же, как растр ядра, — и берёт цвет слоя, в который она попала; вне полос — прежний
  тёмный цвет крышки. Глаз — из обратной матрицы вида. Новый контекст GL получает текстуру заново, новая модель
  сбрасывает старые полосы до ответа ядра. Шейдеры проверены `glslangValidator` (GLSL ES 3.00): компилируются.
  На планшете не запускалось.
- **BCF проверен схемами buildingSMART.** Взяты официальные XSD BCF 2.1 (`BCF-XML`, ветка `release_2_1`:
  `markup.xsd`, `visinfo.xsd`, `version.xsd`) и 20 официальных тестовых файлов оттуда же (`Test Cases/v2.1`).
  Найдено и исправлено:
  - `Guid` у `Viewpoints` и `VisualizationInfo` был `<guid темы>-vp` — схема требует вид UUID. Теперь это GUID темы с
    перевёрнутыми первыми восемью цифрами: тот же для той же заметки, не совпадает с темой.
  - Тема другой программы при любой записи файла переписывалась нашей разметкой: пропадали комментарии, метки,
    назначенные, ссылки на документы, связанные темы, все точки обзора, кроме первой, и файлы в корне BCF
    (`project.bcfp`, схемы расширений). Теперь тема из файла пишется байт в байт как была; `resolve_note` меняет в ней
    только `TopicStatus`, `ModifiedDate`, `ModifiedAuthor` (порядок элементов — по `markup.xsd`). Файлы корня
    сохраняются.
  - Прогон всех 20 файлов через ядро (`notes`, `add_note` со снимком, `resolve_note` первой темы): все читаются,
    ни один файл не потерян, меняется только `markup.bcf` закрытой темы, новые файлы проходят схемы. Ошибки схем,
    которые есть в самих тестовых файлах (`VerbalStatus` в комментарии, цвет `3498db` строчными, тема без
    `CreationAuthor` в MaximumInformation), остаются как были — это их файлы.
  - Модульный тест `a_topic_of_another_program_comes_back_as_it_was`.
- Сторонней BIM-программой (BIMcollab, Solibri, Bonsai) файл не открывался: на планшете их нет, здесь ставить
  пакеты не дают; онлайн-сервиса, который принимает загрузку `.bcf`, у меня нет. Схемы и тестовые файлы
  buildingSMART — это то, чем такие программы сами проверяются.

## 2026-12-14 (3) — возврат через иконку в панели задач, подсветка после пересоздания вида, «Сохранить» в «Файлах»

Ошибки приёмки 1.3.1 на планшете (проверки 19–20 и 21), не закрытые до `825e933`.

- **Правки терялись при возврате через иконку приложения в панели задач** (через «Обзор» сохранялись). `MainActivity` —
  `singleTask`: запуск с иконки закрывает вид над ней, `onNewIntent` открывает вид заново. Прежняя `ViewerMemory` ждала
  строгого порядка: старый вид в `onDestroy` кладёт сессию (`park`), новый в `onCreate` её берёт (`takeParked`). Если
  система создаёт новый вид раньше, чем уничтожает старый, новый ничего не находит и открывает файл заново, а старый
  потом паркует сессию, которую никто не возьмёт. Это гипотеза: лога жизненного цикла с планшета нет, причина не доказана.
  Теперь порядок не важен: вид публикует запись о сессии (`publish`) в `onPause` и `onDestroy`; новый вид её занимает
  (`claim`) и становится владельцем; старый в `onDestroy` спрашивает `leave` и не закрывает сессию, у которой уже есть
  преемник, а без преемника оставляет её ждать (как прежде `park`). Убитый системой процесс этим не лечится: вид читает
  файл заново и пишет `viewer_edits_lost`, как раньше. Условие `!isChangingConfigurations` убрано: при повороте экрана
  новый вид тоже занимает сессию, закрывать её нельзя.
- **Подсветка и изоляция пропадали при пересоздании вида.** `ViewerMemory.ViewState` получил `filter` (`ViewFilter`), он же
  пишется в `Bundle` (`viewer3d.highlight`, `viewer3d.isolate`). Фильтр из нового запроса `show` сильнее восстановленного.
- **«Сохранить» в «Файлах» 3D-вида.** Те же кнопки, что в конце «Правки» (`saveTools()`, одна функция для обоих мест):
  «Сохранить» для файла из папки обмена, «Сохранить сюда» для своей модели, «Сохранить как IFC».
- Проверено: `ViewerMemoryTest` 15 (JVM; в том числе оба порядка «новый вид до уничтожения старого» и «после»).
  **Не проверено:** сборка Android, поведение на планшете — проверки 24–26 из ТЗ T28.

## 2026-12-14 (4) — замеры в IFC-виде, окошко с цифрами у пальца при замере (2D и 3D)

Замечание владельца по приёмке 1.3.1: в «Правке» IFC нет замеров; при замере у пальца нужно окошко с числами в реальном
времени. Призрак, живая карточка переноса и Z числом уже были (`825e933`), их это не трогает.

- **Ядро.** `measure_points` принимает точки из трёх чисел `[x, y, z]`: расстояние даёт `distance, dx, dy, dz, horizontal,
  angle` (азимут в плане) и `slope` (градусы); угол — `degrees` в пространстве (+ `degenerate`); площадь — векторная
  площадь (формула Ньюэлла), `perimeter`, `points`, `normal` (null, если площади нет) и `flatness` (наибольшее расстояние
  точки от плоскости через их центр). Все точки из двух чисел — прежний плоский расчёт; смесь двух и трёх — `bad_args`.
  Операция глобальная и работает через сессию; экран зовёт её через `IfcEditor.measure`. Числа считает только ядро.
  Тесты: `snap::points_in_space_are_measured_in_space`, `measure_jni::the_viewer_measures_in_space_through_the_session_of_an_ifc_model`.
- **Точка под пальцем (`MeshRay`, `OrbitCamera.ray`).** Процессор пересекает луч с теми же треугольниками, что рисует GPU
  (буфер `MeshModel`): элемент отбрасывается по ящику, треугольник — Мёллер–Трумбор с двух сторон; непрозрачное побеждает
  прозрачное; выше сечения не попадаем. `snap` тянет точку к ближайшему углу попавшего треугольника в пределах 22 px. Луч
  берётся на GL-потоке (там камера), перебор идёт на потоке `sikkatu-aim`, из очереди считается только последний ход.
  Время на большой модели не мерилось.
- **Прицел (`GlSceneView.startAim`).** Палец вниз и движение — `onAim`, отпускание — `onCommit`; второй палец снимает прицел
  и отдаёт жест камере; `aimOrbit` даёт вращение одним пальцем (кнопка «Вращение» / «Прицел» на панели замера). В режиме
  замера тап не выбирает элемент и не жмёт маркеры, двойной тап не вписывает вид. Курсор мыши целится без нажатия.
- **Слой поверх вида (`Overlay.kt`, `GlOverlayView`).** Точки и линии замера заданы в пространстве модели и
  проецируются камерой каждого кадра (`OverlayProjector`), окошко — в пикселях у пальца; `GlOverlayView` лежит над
  `GlSceneView` и касаний не берёт. Линии рисуются поверх модели (видны сквозь стены). Это отдельно от призрака и
  `PreviewShapes`: там GL, здесь Canvas, потому что нужен текст.
- **Шаги замера (`MeasureSteps`, чистый Kotlin).** Правила листа чертежа: расстояние и угол стоят, пока следующая точка не
  начнёт новый замер; площадь замыкается сама с третьей точки или кнопкой «Закончить». Что спросить у ядра для результата и
  для окошка и что нарисовать, решает этот класс. `MeasureMode` вынесен из `FileLibraryStore.kt` в свой файл (для тестов
  на JVM). Кнопки замера стоят первой группой `editTools()`, значит и в полосе справа. Другие режимы (постановка, трасса,
  тройник, перенос/копия/поворот) снимают замер; правка модели сбрасывает его точки (центр модели мог сдвинуться).
- **2D.** В режиме замера палец целится (привязка прежняя), рядом окошко, от последней точки пунктир, отпускание ставит
  точку; лист двигают и масштабируют двумя пальцами (раньше одним пальцем двигали лист, точку ставили тапом).
- **Строки:** `strings_t28.xml` (en, ru, zh): окошко (`meas_*`), строка результата (`m3_result_*`, `m3_not_flat`),
  «Вращение» / «Прицел» с подсказками; значки `ic_rotate`, `ic_t_point` (новых рисунков нет).
- **Не сделано:** привязка в 3D только к углам попавшего треугольника (нет рёбер и середин); площадь не из одной плоскости —
  площадь натянутой поверхности (строка результата говорит об этом при отклонении больше 5 мм).
- **Проверено:** Rust (rustc 1.97 с `--ignore-rust-version`, крейт требует 1.99, `--features cli`): `--lib` 100
  (из них `snap` 5), `api_global` 18, `measure_jni` 2, `pick_snap` 6 (+1 ignored) — прошли. Весь набор не гонялся: тестовым
  бинарникам не хватило места на диске; остальные наборы этот патч не трогает. JVM: `MeasureStepsTest` 8, `MeshRayTest` 7, `OverlayTest` 6, `OrbitCameraRayTest` 7,
  `OrbitCameraTest` 13, `ResourceStringsTest` 7, `MiniMarkdownTest` 5, `DarkListsTest` 2 — прошли. Строки: 982 ключа в трёх
  языках, подстановки совпадают. Компилятор Kotlin по `GlSceneView`, `GlOverlayView`, `MeasureBar` и новым участкам
  `Viewer3dActivity` и `DxfCanvasView` против рукописных заглушек Android API.
  **Не проверено:** сборка Android; экран на планшете (цвета, размер и место окошка, скорость прицела на большом доме, мышь,
  китайские строки) — проверки 27–33 из ТЗ T28.

## 2026-12-14 (5) — T29: подъём пальцем по оси Z, ось на экране

Просьба владельца после приёмки 1.3.1 («люди должны видеть, куда двигают, как и ось Z»): в `825e933` Z можно было
только ввести числом, палец носил призрак по полу.

- **Переключатель в карточке переноса и копии**: «По полу» / «Вверх и вниз» (`LivePanel.Step` получил значок и вид,
  `LivePanel.setSteps` меняет кнопки, не трогая чисел). Во втором режиме `GlSceneView.MoveListener.alongZ()` — true:
  палец несёт призрак по вертикали через середину элемента (`OrbitCamera.heightOnVertical` для пикселя касания и
  текущего, разность — подъём), `onLiftProgress` / `onLiftBy` пишут `Live.drag[2]` / `shift[2]`; тап «поставить сюда»
  по вертикали ничего не ставит. Взгляд почти строго сверху подъёма не даёт (`onLiftBlocked`): строка просит повернуть
  вид. Поворот (`TURN`) всегда по полу.
- **Ось Z видна с начала переноса**: штрихом через середину элемента там, где он встанет, от половины его высоты ниже
  низа до половины выше верха (не меньше метра высоты), с буквой «Z» на конце (`OverlayItem.Label` — слово у точки
  модели, рисуется с белой обводкой); серая, пока палец носит по полу, красная — в режиме «Вверх и вниз»; плюс путь от
  прежней середины к новой. У поворота — вертикаль, вокруг которой он идёт. Слой тот же, что у замеров
  (`GlOverlayView`); `endLive` его чистит, только если перенос был (замер рисует свой слой сам).
- **Строки:** `strings_t29.xml` (en, ru, zh): «По полу», «Вверх и вниз» с подсказками, просьба повернуть вид;
  подсказка переноса упоминает оба способа. Значок `ic_axis_z` (новый, в стиле остальных: обводка 2 px) и `ic_move`.
- **Проверено:** JVM `OverlayTest` 7 (новый: подпись проецируется в точку и пропадает за камерой), `OrbitCameraRayTest` 7,
  `MeasureStepsTest` 8, `MeshRayTest` 7, `ViewerMemoryTest` 15, `ResourceStringsTest` 7 — прошли. Компилятор Kotlin
  по `GlSceneView`, `GlOverlayView`, по изменённым частям `LivePanel` (кнопки) и по всему разделу переноса, копии и
  поворота `Viewer3dActivity` против рукописных заглушек Android API (нарочно внесённую ошибку ловит).
  **Не проверено:** сборка Android; экран на планшете (проверки 34–36 ТЗ T29).

## 2026-12-14 — Выпуск 1.3.3 (версия 13)

По команде владельца (2026-12-14): выпуск сразу вместе с T29, всё, что слито после 1.3.2.

- `app/build.gradle.kts`: `versionName` 1.3.3, `versionCode` 13; `changelogs/13.txt` (en-US 459, ru-RU 426, zh-CN 163 знака);
  `CHANGELOG.md` — раздел 1.3.3 (бывший «Unreleased»: остаток ТЗ 3, призрак и живые числа, полоса инструментов, T28,
  T29); `docs/fdroid/com.sikkatu.sikkatucad.yml` приведён к 1.3.3 / 13 (`commit: v1.3.3`); пример паспорта в
  `docs/API.md` показывает 1.3.3.
- README (en, ru, zh) и README в приложении (`tools/sync_readme.py`): раздел IFC переписан по тому, что есть
  (стены со слоями и стыками, помещения, плиты, лестницы, палитра и своя палитра, трассы, проёмы и гильзы, листы
  стен, проверка модели, замечания BCF, стандартные наборы, призрак и ось Z, замеры, полоса инструментов); в
  чертежах — замер с окошком, перенос с призраком, текст любой письменности; у API — `summary`, `model_check`,
  модель одним запросом. Описание F-Droid (`full_description.txt`): три новые строки про IFC и окошко замера
  (en-US 3345, ru-RU 3365, zh-CN 1291 знак из 4000).
- `rust-bridge/assets/ifc_standard_sets.bin` (определения `Pset_*`/`Qto_*`) написан в проекте, не взят из
  `ifc-template-catalog` (владелец, 2026-12-14): строка `NOTICE.md` о каталоге buildingSMART остаётся верной.
- Тег `v1.3.3` ставится на merge-коммит этого PR после зелёного CI. Экраны T28 и T29 на планшете ещё не приняты;
  ошибки приёмки — в следующий выпуск, тег не переставляется.

## 2026-12-15 — ТЗ SikkatuCAD 5 одним патчем: С22–С26, С28, С31 (без выпуска и тега)

База — `fbd39d1` (выпуск 1.3.3, `main`). Версия не меняется (1.3.3 / 13), тега нет; `changelogs/14.txt` и раздел
«Unreleased (1.3.4)» в `CHANGELOG.md` написаны заранее для выпуска 1.3.4 (владелец, 2026-12-16: выпуск и тег —
`v1.3.4`, а не `v1.4.0` из ТЗ, и только когда закончим все этапы). С27, С29 и С30 не делались (ниже почему).

**С22. Текст чертежей.**
- Новый `rust-bridge/src/text_layout.rs`: `text(&Text)` и `mtext(&MText)` дают строки `Line { at, s, h, w }` — левый
  конец базовой линии каждой строки в OCS — и поворот. TEXT: 72 (лево, центр, право, «по ширине» 3 — высота
  масштабируется, «середина» 4 — центр по обеим осям, «вписать» 5 — высота из 40, буквы тянутся до точки
  выравнивания) и 73 (база, низ — выше на свисание `font::descent()`, середина — ниже на h/2, верх — ниже на h),
  коэффициент ширины стиля. MTEXT: 71 (столбец и ряд), шаг строк `font::LINE_STEP` = 1,6 × коэффициент 44 × h, верх
  блока — верх прописных первой строки, низ — база последней, каждая строка выравнивается по своей ширине, перенос по
  пробелам при 41 > 0 (слово не рвётся, не больше 500 строк). Ширину 10, которую `acadrust` ставит MTEXT без кода 41
  (`READER_DEFAULT_WIDTH`), перенос не считает шириной: иначе любая заметка из другой программы ломалась бы на слова.
- `scene_emit.rs`: TEXT и MTEXT идут через `text_layout`, по `Prim::Text` на строку; у `Prim::Text` новое
  необязательное поле `w` (ширина строки на экране, когда буквы растянуты или строку мерило ядро); JSON пишет `"w"`
  только когда оно есть. Размеры (`dim_build.rs`) ставят число по центру своей ширины и пишут TEXT блока `*D` с
  выравниванием «середина» и точкой в центре; ячейки таблиц (`table_build::parts_in`) берут высоту: своя у
  содержимого (флаг 128 или не 0,18) → стиль ячейки, строки, столбца, базовый → стиль таблицы (`TableStyle` по
  `table_style_handle`, строки заголовка, шапки, данных) → высота содержимого → 0,4 строки.
- `draw_ops.rs`: MTEXT, сделанный `add` или выноской, получает ширину 0 (было 10 от библиотеки: в AutoCAD заметка
  ломалась после каждого слова); `add` принимает `width`. Заметка выноски стоит серединой по высоте у конца, с той
  стороны, откуда пришла выноска. `text_corners` учитывает `w`.
- Растеризатор и GL (`render_scene.rs`, `text_mesh`) растягивают строку до `w`.
- Приложение: новый `DrawingText.kt` (размер шрифта по измеренной доле прописной в шрифте устройства, растяжение до
  ширины ядра, рамка вместо подписи меньше 3 px). В `DxfCanvasView` убраны 0,45 × высоты и нижний предел 18 px.
- Байты без правок те же: тесты правки без потерь не менялись и проходят.

**С23.** `lib.rs`: `open_path` разделён на `read_session` (чтение без таблицы) и вставку; `api_global.rs`: `with_named`
находит или читает файл вне замка и затем вставляет сессию и выполняет операцию под одним захватом `with_sessions`
(перепроверяя, не открыл ли тот же файл другой поток). Через него идут ветка операций по умолчанию, `open` и
`call_bytes`. Тест `many_threads_on_more_files_than_the_cap_never_lose_their_session` — 8 потоков × 40 вызовов на 8
копиях `dimension-linear.dxf`: 0 отказов.

**С24.** `raster/mod.rs`: штрихи по образцу типа линии в пикселях экрана (`dash_px`: длины × `$LTSCALE` × масштаб
объекта, точка 2 px, образец с периодом меньше 14 px — сплошной, как `LinePattern.kt`), фаза продолжается через
углы полилинии (`dash_runs`), больше 20 000 штрихов — сплошная, штриховка всегда сплошная. `view.rs`: `lineweights`
по умолчанию `true`. Тест `a_view_dashes_a_dash_dot_axis_where_its_pattern_says` (SKT_DASHDOT, 700×60: штрих около
60 px, точка 2 px, разрывы около 15 px ± 2).

**С25. Эскиз дома.** Новый `rust-bridge/src/sketch.rs`: слои соглашения Sikkatu (`SKT_PLOT`, `SKT_ROOM[-N]`,
`SKT_LABEL[-N]`, `SKT_ENTRY`, `SKT_NORTH`, `SKT_DOOR[-N]`, `SKT_WINDOW[-N]`, `SKT_STAIR[-N]`), `new_dxf
{template:"house_sketch"}` (мм, слои с цветами, APPID `SKT`, привязка и сетка 100 мм), действие `sketch_add` (один
шаг истории на часть; имя помещения — MTEXT 250 мм в полюсе недоступности контура, XDATA `kind:<kind>`; дверь и окно
встают на ближайшую сторону помещения своего этажа) и операция `sketch` — чтение с проверками и порогами
`sikkatu-brief/src/sketch.rs` и `data/sketch.json` Sikkatu (`fa449c6`), плюс свои коды для того, что видно только при
рисовании (`sketch-label-missing`, `-label-many`, `-opening-off-wall`, `-stair-missing`, `-plot-missing`,
`-plot-many`). Виды помещений распознаются и по словам на четырёх языках (`kind_of_name`). Проверено чтением нашего
файла кодом Sikkatu (временный пример в `sikkatu-brief`, не в патче): 1 участок, 5 помещений, все виды известны,
замечаний нет. Приложение: `HouseSketch.kt`, флажок «Эскиз дома» в диалоге нового чертежа, инструменты в панели
правки (этаж 1–3, участок прямоугольником и по точкам, помещение так же, дверь 900, окно 1200, лестница, вход, север,
сетка 10 см), «Проверить» (список замечаний, тап подсвечивает место на листе, подписи площадей), «Отправить в
Sikkatu» (`sketch.dxf` в папку проекта API или «Поделиться»).

**С26.** 3D-просмотрщик опрашивает `status` своей сессии: при `disk_changed` и другом sha-256 файла папки API без
правок читает файл заново тихо, с правками спрашивает «Открыть новую версию» / «Оставить мои» (`ignoredSha` —
повторно не спрашивает о той же версии). `show` для чертежа: `highlight` и `isolate` по GlobalId из XDATA `SKT`
`guid:<GlobalId>` (или по handle): ореол цветом у выбранных, остальные бледнеют (`saveLayerAlpha` 70), полоска внизу
с числом и «Показать всё». Тест ядра: замена IFC под открытой сессией даёт `disk_changed`, как у DXF.

**С28.** `Timings.kt` (кольцо замеров, среднее, p95, худший, JSON; пик памяти из `VmHWM`). «Тест FPS» на чертеже
(панель слоёв и вида) крутит вид по кругу и пишет кадры, касания и привязку в `Android/data/com.sikkatu.sikkatucad/files/measurements/drawing-<время>.json`; «Тест
FPS» 3D пишет ещё время до первого кадра (`GlSceneView.onFirstFrame`) и пик памяти. **Числа на планшете не сняты**
(нет устройства): их нужно записать сюда после прогона на `house-full-swept.ifc` и `plan-sheet b10`.

**С31. Испанский (Мексика).**
- `values-es/`: 1061 строка во всех 18 файлах `strings*.xml` (987 выпуска 1.3.3 и 74 новых этого патча в
  `strings_c5.xml`, они сразу на четырёх языках); `AppLanguage.localeFor`: `es` и системный испанский любого региона → `Locale("es","MX")`;
  `formatNumber` (CLDR: «1,234.5»), `formatHistoryTime` (у испанского ДД/ММ/ГГГГ); «Español (México)» в выборе
  языка главного экрана и 3D. Поля ввода и раньше принимали точку и запятую (`replace(',', '.')`).
- `CoreMessages.kt`: у `Rule` и вводных слов (`Lead`) четвёртый язык; 122 правила (117 прежних + 5 для эскиза; в ТЗ названо 118).
- Ядро: `palette.json` — `es` у всех 106 текстов; `ifc_palette.rs` — четыре языка (`label4`, `lang_index`,
  `LANGS`, слова полей форм); `ifc_spaces.rs` — «Espacio N»; `wall_sheet.rs` — слова листа (*Alzado del muro*,
  *Camisa*, *Vano*, марки `C1`/`V1`). Ответы API агентам остаются английскими.
- `README.es.md`, ссылка «Español» во всех README, `tools/sync_readme.py` делает `ui_readme_full` и из него;
  `fastlane/metadata/android/es-MX/` (заголовок, кратко 60, полное 3787 знаков из 4000) и `changelogs/14.txt` в
  четырёх языках; описания en/ru/zh дополнены (испанский, эскиз, текст на месте).
- Лексика по таблице ТЗ (recámara, trabe, contratrabe, losa, muro, plafón, regadera, contacto, apagador, tablero,
  azotea, cochera ...), обращение на «tú», «dibujo» для чертежа (как в AutoCAD на испанском).
- `tools/export_translation_csv.py` выгружает для носителя все тексты (ресурсы, правила ядра, палитра): 1289 строк,
  без перевода — 0. Правки носителя — отдельным коммитом.

**Не сделано в этом патче.**
- С27 (`take_over_walls`) — отдельная работа с IFC-телами чужих стен и тестами на `house-b` и FZK-Haus; не влезала в
  один патч без риска для стыков.
- С29 (`acadrust` 0.6.9) — по ТЗ только отдельной веткой и по решению владельца.
- С30 (листы бумажного пространства) — новый переключатель и обрезка видовых экранов; следующий шаг.

**Проверено.**
- Ядро (`cargo test --locked --features cli`, debug, хост x86_64): 451 тест в 55 бинарниках (библиотека, `cadtool`, 53 файла
  `tests/`), падений нет; doc-тесты пусты; `cargo check --lib --no-default-features` чист. Ожидание в
  `scene_dimension` поправлено: число размера теперь стоит серединой на середине линии (x = 5 − w/2 по настоящей
  ширине, было 4,7 по грубой оценке). Новые: `text_align` 5, `sketch` 4,
  тесты модулей `text_layout`, `sketch`, `raster` (штрихи), `font::descent`, палитра на четырёх языках; испанский в
  `ifc_walls` и `ifc_sleeve`. Эталоны `tests/golden/` перезаписаны (`GOLDEN_UPDATE=1`) и просмотрены: в
  `dxf_dimension_linear` число размера встало по центру (x 3,5 → левый край 2,82 при ширине 4,36, центр 5,0 — середина
  размерной линии 0–10); в `dxf_3dface` многострочные MTEXT стали строками (TEXT-примитивов 22 → 46); у
  `mep_sonsbeek` три новых строки и сдвиг границ по Y на 0,05 от выравнивания. `dxf_open`: 3dface 71 → 95 примитивов,
  example_2000/2018 1560 → 1563.
- JVM (`./gradlew :app:testDebugUnitTest`): 288 тестов, 0 падений, в том числе новые `DrawingTextTest`, `HouseSketchTest`,
  `TimingsTest`, испанский в `ResourceStringsTest`, `CoreMessagesTest`, `AppLanguageTest`.
- Глазами: `cadtool view` листа `cargo xtask plan-sheet b01` Sikkatu (`fa449c6`) — марки осей в середине кружков,
  названия и площади в середине помещений, оси штрихпунктиром, как у ezdxf; тестовый лист со всеми 9 положениями
  MTEXT и сочетаниями 72/73 — совпадает с ezdxf.
- `tools/check_fdroid_metadata.py`, `tools/sync_readme.py --check`, SPDX в новых файлах.

**Не проверено.** Сборка APK и NDK (только JVM-тесты и компиляция Kotlin); экраны на планшете: эскиз, подсветка на
листе, диалог новой версии в 3D, испанский интерфейс (обрезка текста), замеры С28.

## 2026-12-16 — ТЗ SikkatuCAD 5, остаток: С27 и С30; выпуск 1.3.4

База — `b716d62` (`main` после PR #47 с С22–С26, С28, С31). Владелец решил: выпуск и тег — `v1.3.4` (не `v1.4.0`
из ТЗ), когда сделано всё. В этом патче — С27, С30 и сам выпуск: versionName 1.3.4, versionCode 14, рецепт F-Droid
на `v1.3.4`, `changelogs/14.txt` на четырёх языках (с листами и стенами), раздел `1.3.4` в `CHANGELOG.md`, описания
F-Droid и README на четырёх языках. С29 не делался (ниже).

**С27. «Взять стену себе».** Новый `rust-bridge/src/ifc_doc/ifc_take_over.rs`: действие `take_over_walls
{targets?}` и операция с тем же именем.
- Что берётся: прямая ось (`IfcPolyline` на одной прямой или `IfcTrimmedCurve` по `IfcLine`); тело по сетке
  треугольников: все вершины на двух гранях (толщина одна, 5 мм), низ горизонтален, верх — одна прямая (нижняя и
  верхняя оболочки точек «вдоль оси × высота», вертикальные торцы не в счёт). Сумма слоёв
  `IfcMaterialLayerSetUsage` должна равняться толщине тела; порядок слоёв переводится в порядок SikkatuCAD (от
  правой грани к левой) по `DirectionSense` и стороне локальной оси y.
- Как: `place_delta` ставит начало системы стены в начало линии на низ тела, а то, что поставлено в стену
  (проёмы, двери, окна), возвращается в прежнее место в мире; новые `Axis` и `Body` (скат — уровень, обрезанный
  плоскостью верха: `IfcBooleanClippingResult` + `IfcHalfSpaceSolid`, AgreementFlag = .F., нормаль в материал);
  слои — заново через `layer_ops` (общий набор остаётся другим стенам); `SKT_Wall`: `Thickness`, `Height`,
  `Justify`, `Offset`, у ската `HeightEnd`. `body_solid` находит выдавливание и под обрезкой, `walls_in` берёт
  высшую из двух высот, `split_wall` стену со скатом пока не режет.
- Концы: конец, стоящий на грани соседа (угол граней, тавр), или у колонны, где сходятся стены (Sikkatu обрывает
  стены за 150 мм до узла с колонной), переходит на осевую линию соседа; затем `ifc_walls::follow` строит стыки в
  том же шаге. Колонна ищется по коробке тела и высоте, не по этажу: колонны `house-b` стоят на первом этаже и
  проходят второй.
- **Для Sikkatu (фаза 7):** взятые стены `house-b` доходят до узлов и проходят сквозь колонны, как стены SikkatuCAD,
  нарисованные от узла до узла; ось стены становится 0…3600 вместо 150…3450. `GlobalId` и `SKT_Element` те же, но
  `edits.import` должен понимать, что длина оси изменилась из-за взятия, а не правки человека (или пересчитывать
  обрезку у колонн сам).
- Тесты `tests/take_over_walls.rs`: `house-b` (IFC, записанный `sikkatu_ifc::export` из `tests/fixtures/house-b`
  Sikkatu `a3e555a`, лежит в `rust-bridge/tests/fixtures/sikkatu-house-b.ifc`): 51 из 51 взята, GlobalId те же,
  `SKT_Element` на месте, 98 концов из 102 сведены, `wall_end_short` нет; северная длинная стена сдвигается на
  0,5 м с `drag_joined` — стоящие на ней идут за ней, щелей нет. FZK-Haus: 9 стен первого этажа взяты (слои
  ArchiCAD сохранены, сумма = толщина), 4 стены мансарды оставлены с причиной (два фронтона, две с уступом верха на
  173 мм). Своя модель из двух стен в духе Sikkatu (сторона в плоскости оси, протянутая на толщину): скат 2,5 → 3,5 м
  взят с двумя высотами, коробка тела 0…3,5 м; фронтон оставлен.
- Приложение: «Взять стены себе» в инструментах IFC (выбранную стену или все стены других программ), ответ —
  «Взято стен: N; оставлено: M» и первая причина на языке приложения (правила `CoreMessages` для 13 причин; редкие — по-английски).

**С30. Листы.** Новый `rust-bridge/src/layout.rs`: операция `layouts` и `scene {layout}`.
- Лист: свои объекты (через `build_scene_of` — общий путь со сценой модели) и модель через каждый видовой экран:
  `лист = центр + R(twist) · (модель − target − view_center) / масштаб`, масштаб = `view_height / height`; отрезки
  и полилинии режутся по рамке экрана (Лянг — Барски), заливки — Сазерленд — Ходжман, дуга, которую рамка режет,
  идёт ломаной, текст и точка — целиком по точке вставки; замороженные в экране слои пропускаются; экран id 1 и
  выключенные экраны ничего не рисуют; рамка экрана — замкнутая полилиния типа `VIEWPORT` на его слое. Толщины и
  штрихи масштабируются вместе с экраном. Примитивы модели сохраняют свои handle, `paper_handles` называет объекты
  самого листа.
- Приложение: «Модель / листы» в панели вида, полоска «Лист A3: только просмотр и измерения» с кнопкой «Модель»;
  на листе пик и измерение идут по тому, что на экране (`core = null`), правка закрыта; объект модели —
  «Показать в модели» (переход и выбор). Новая сцена модели (правка, новая версия файла) снимает лист.
- Тесты `tests/layouts.rs`: лист `A3` пробы S-DXF Sikkatu (`rust-bridge/tests/fixtures/sikkatu-s-dxf-probe.dxf`,
  `spikes/dxf/out/probe.dxf` из `a3e555a`): масштаб 50, рамка модели 21 000 × 14 850 мм ложится в 0…420 × 0…297,
  размер 6000 мм — 120 мм бумаги от x = 50 мм, текст листа 3,5 мм, текст модели в 50 раз меньше. Листы
  `example_2000.dxf` и `example_2018.dwg` перечисляются и рисуются (Layout1 и Layout2; в DWG у Layout2 есть экран,
  в DXF той же сцены — нет: так читает `acadrust`). Синтетический лист: отрезок режется рамкой, замороженный слой
  не виден, рамка экрана есть. Глазами (matplotlib по JSON сцены): лист A3 — рамка, штамп, таблица, размер, оси,
  штриховка на месте, как в AutoCAD.
- Не сделано: экран с обрезкой по многоугольнику (берётся прямоугольник), `view`/`view_set` листа.

**С29 (`acadrust` 0.6.9) не сделан**: по ТЗ — отдельная ветка, в один день с PR Sikkatu и с прогоном проб
S-DXF / S-IFC Sikkatu. В выпуск 1.3.4 его не смешиваю: смена библиотеки чтения и записи — риск для «байты без
правок те же», а выпуск должен быть проверенным. Следующий шаг — отдельный патч. Проба (`cargo check --lib` с
`acadrust = "=0.6.9"`, вне патча): шесть ошибок типов, все одного рода — `EntityType::MText` и
`EntityType::Dimension` теперь держат `Box` (`scene_emit.rs` 865–866, `sketch.rs` 776, `draw_ops.rs` 424, 478, 585);
что изменилось в чтении и записи, покажут тесты правки без потерь в той ветке.

**Проверено.** Ядро (`cargo test --locked --features cli`, debug, x86_64): 461 тест в 58 прогонах (библиотека, `cadtool`, 55 файлов `tests/`, doc-тесты), падений нет; новые: `take_over_walls` 3, `layouts` 3, тесты модулей `ifc_take_over` и `layout`; `cargo check --lib --no-default-features` чист. JVM: 289 тестов, 0 падений.
`tools/check_fdroid_metadata.py --release`, `tools/sync_readme.py --check`.

**Не проверено.** APK и экраны на планшете (листы, «Взять стены себе», испанский), замеры С28.

## 2026-12-16 — выпуск 1.3.5: исправления после проверки 1.3.4 и сверки с Sikkatu

База — `cd19ca3` (`v1.3.4`). ТЗ «SikkatuCAD 1.3.5» сделано одним патчем: все пункты А, Б, В и Г1–Г3. Файлы для тестов
из архива ТЗ лежат в `rust-bridge/tests/fixtures` (источники — в `README.md` там); `sikkatu-house-b.ifc` заменён
версией Sikkatu `ab8b066` (плита-ростверк как `IfcFooting`), `take_over_walls` берёт из неё те же 51 стену.

**А1. Номер 0.** `ensure_app` (`sketch.rs`), `set_xdata_guid` (`edit.rs`) и `ensure_linetype` (`linetypes.rs`) дают
записи номер `doc.allocate_handle()`. Страховка `assign_missing_handles` (`lib.rs`): перед каждой записью
(`save_drawing`, лист стены `wall_sheet.rs`) номер получает каждая запись LTYPE, LAYER, STYLE, APPID, DIMSTYLE, UCS,
VIEW, VPORT, BLOCK_RECORD с пустым номером, у BLOCK_RECORD ещё `block_entity_handle` и `block_end_handle`; номера,
которые есть, не трогаются (байты правки без потерь те же: тесты `roundtrip` прошли). Тест: эскиз на двух этажах,
`set_linetype` DASHED, `add_layer` с CENTER, `set_xdata_guid`, лист стены — нет кода 5/105 со значением 0 и двух
одинаковых номеров. Сохранённый эскиз открыт ezdxf, команда `awk` из ТЗ ничего не печатает.

**А2. NUL.** `c_string` (`lib.rs`) заменяет `\0` на пробел; ею отвечают `make_err` и все `cb_*`. Тест вызывает
`cb_open` на `nul-in-group-code.dxf`: строка `ERR:…`, процесс жив, `cb_free_string` её освобождает.

**А3. Колонны.** `space_not_closed` (`ifc_check.rs`): конец стены присоединён ещё, если он в прямоугольнике тела
колонны (план, допуск `JOIN_TOL`, колонна по высоте пересекает стену — колонны Sikkatu первого этажа проходят и
второй) или если соосная стена продолжается от другой грани колонны. Тест: комната 6 × 3 м с колонной в углу и
колонной в узле перегородки и тавра — 0; без колонн — есть; стена, остановленная в 0,5 м от соседа, — ровно 1;
`sikkatu-house-b.ifc` — 0 (было 53).

**А4. Копия.** `save` (`edit.rs`): у сессии с исходным файлом цель — не он → `copy: true`, `saved_rev` не меняется,
`unsaved` как было; поверх исходного и у сессии без файла (`new_dxf`, `new_ifc`) — как раньше. Тест по шагам ТЗ.

**А5.** Сообщения перевода текстов, сохранения и ссылки — в ресурсах (`tr_*`, `ui_cannot_open_link`) на четырёх
языках. Выбор языка: названия языков по-своему, заголовок, «Как в системе» и «Отмена» — на языке интерфейса и
вторым словом по-английски (`AppLanguage.withEnglish`).

**Б1–Б3. Эскиз.** `sketch-opening-off-wall`: середина проёма дальше 300 мм (`OPENING_REACH_MM`) от всех сторон
помещений своего этажа; `p01` и `p02` проходят без него, дверь в 400 мм от стены — одно предупреждение. Подпись с
`kind:other` и раньше не давала `sketch-label-unknown` — теперь это закреплено тестом и описано. Виды `dining` и
`stair` (15, как у Sikkatu) в ядре, приложении и строках; слова подписей на четырёх языках; помещение вида `stair`
на нижнем этаже снимает `sketch-stair-missing`. `docs/API.md`: коды SikkatuCAD `sketch-label-missing` и
`sketch-label-many` названы своими, с тем, что делает Sikkatu.

**Б4. «Отправить в Sikkatu».** Сначала проверка (`sketch`); если есть ошибки уровня `error`, список и «Отправить всё
равно» / «Проверить»; затем папки проектов и всегда последним «Поделиться…» (`HouseSketch.sendTargets`,
`HouseSketch.blocking`, тест JVM). Пишется копия (А4).

**Б5. Опора пола.** `space_no_slab`: опора — `IfcSlab` или `IfcFooting` с верхом в тех же пределах; точка — внутри
помещения, дальняя от сторон (по треугольникам низа тела: стороны — рёбра без пары; сетка и середины треугольников).
Тест: помещение без плиты — 1; над `IfcFooting` во всю площадь — 0; Г-образное над плитой своей формы — 0;
`sikkatu-house-b.ifc` — 0 (было 7).

**В1.** Строки таблиц `docs/API.md` для всех операций и действий из ТЗ; тест `tests/api_md.rs` читает `API_OPS`,
`GLOBAL_OPS`, `CAD_ACTIONS` и `ACTIONS` IFC из исходников и ищет каждое имя в первом столбце таблиц.

**В2.** `cargo clippy --locked --features cli --all-targets -- -D warnings` чист. Исправлено то, что исправляется
без спора (приведения, `is_multiple_of`, `is_none_or`, `rfind`, `div_ceil`, `repeat_n`, `?`, `sort_by_key` и др.,
частью `cargo clippy --fix`, затем вручную: `&Path`, `to_local(self)`, тесты); стилевые линты, где правка неуместна,
выключены в `[lints.clippy]` `Cargo.toml` с причиной у каждого (`chunks_exact_to_as_chunks`,
`needless_range_loop`, `type_complexity`, `too_many_arguments`, отступы списков в документации,
`items_after_test_module`, `neg_cmp_op_on_partial_ord`), точечно — `approx_constant` (сдвинутое 1/√3),
`if_same_then_else` (буфер глубины), `large_enum_variant` (`Doc`), `not_unsafe_ptr_arg_deref` (`cb_free_string`).
CI: шаг clippy с `-D warnings` (`components: clippy`), тесты — профиль `ci` (`release` без LTO, 16 единиц
кодогенерации) вместо часа сорока пяти с LTO. `rustfmt` не включён: необязательный пункт, 1 230 расхождений —
отдельным коммитом одного форматирования, когда владелец решит.

**Г1.** `splash_icon` во всех плотностях — WebP качества 90 (`Pillow`, `method=6`): 2 259 643 → 358 002 байт.
Снимок заставки до и после на планшете — за кодером.

**Г2.** `ApiRouter.resolveOut`: абсолютный `reply_path` / `reply_png` внутри `dataDir` приложения — `bad_args`, кроме
каталога API и `getExternalFilesDir`; тест JVM.

**Г3. Задача перед Google Play:** `targetSdk` 35 (Play с августа 2025 требует не ниже 35 и поднимает планку каждый
год). При 35 Android 15 рисует под системными панелями (edge-to-edge): проверить все экраны, отступы от строки
состояния и навигации. Для F-Droid не нужно; в 1.3.5 не делалось.

**Выпуск.** versionName 1.3.5, versionCode 15, `changelogs/15.txt` на четырёх языках, рецепт F-Droid на `v1.3.5`,
раздел 1.3.5 в `CHANGELOG.md`, README на четырёх языках (эскиз: проверка, «Поделиться…», 15 видов) и в приложении.

**Проверено.** Ядро (`cargo test --locked --features cli`, debug, x86_64): 469 тестов в 60 прогонах, 0 падений (новые: `release_135` 7, `api_md` 1; `edit_api` поправлен под А4: копия оставляет `unsaved`, сохранение поверх исходного — нет); `cargo check --lib --no-default-features` чист. JVM: 292 теста,
0 падений. `cargo clippy … -D warnings`, `tools/check_fdroid_metadata.py --release`, `tools/sync_readme.py --check`.

**Не проверено.** Сборка APK и экраны на планшете: приёмка ТЗ, пункты 4 и 5 (эскиз на двух этажах → «Проверить»,
«Отправить в Sikkatu» → «Поделиться» → `inputs/sketch.dxf`, `sikkatu sketch read` и `plan from_sketch`, перевод
текстов на `nul-in-group-code.dxf`), снимок заставки.

**После проверки на планшете (PR #49).** Шаблон `house_sketch` по замыслу С25 даёт пустой лист со слоями `SKT_*`,
миллиметрами и сеткой 100 мм; участок, помещения, двери, окна и лестница рисуются инструментами эскиза в панели
«Инструменты рисования», так что «Участок не нарисован» на пустом эскизе — верный ответ. Найдено настоящее: пустой
эскиз открывался на листе пустого чертежа, 1000 × 700 единиц, то есть 1 × 0,7 м, и участок, нарисованный во весь
экран, был меньше 3 м — проверка назвала бы единицы подозрительными. Теперь пустой эскиз открывается на 40 × 28 м
(`HouseSketch.SHEET`, `emptySheet`; тест JVM), а строка состояния после создания говорит начать с «Участок», затем
«Помещение». JVM: 293 теста, 0 падений.

## 2026-12-22 — `acadrust` 0.6.9: чтение, запись и рисунок чертежей (ТЗ 4, патч 2)

База — `ec19465` (`main` после PR #53). Ошибки 22, 23, 27, 28 и 50 ТЗ 4, `serde_json`. Версия и тег не меняются.
Проверочный набор — те же 468 файлов, что в ТЗ: `test/test-data` LibreDWG, `examples_dxf` и `integration_tests/data`
ezdxf, свои образцы. «Было» — `main` с `acadrust` 0.5.5, «стало» — этот патч, один сервер и одни скрипты.

**Зависимости.** `acadrust` =0.5.5 → =0.6.9, `serde_json` 1.0.151 → 1.0.157. `MText`, `Dimension`, `Hatch`, `Table` и
`Viewport` теперь лежат в `Box`. Новые пакеты: `foldhash`, `oem_cp`, `phf`, `phf_shared`, `siphasher`, `whichever`,
`whichever-macros` (сборка Android: 146 → 153 пакета, все со свободной лицензией). Библиотека выпуска для x86_64:
23 530 200 → 26 315 648 байт.

**Чтение (`cad_read.rs`).**
- Повреждённый или недокачанный DWG — ошибка `the file is damaged or was not downloaded completely` (`model_broken`), а
  не пустой лист. Библиотека часть таких файлов открывает пустыми или без части объектов, поэтому до чтения сверяется
  то, что файл говорит о себе. R13–2000: таблица разделов против размера, CRC-16 заголовка, классов, каждой страницы
  карты объектов и каждого объекта. R2004–2018: копия заголовка в конце файла (её место — поле 0x34) и раздел тел
  `AcDb:AcDsPrototype_1b`; суммы страниц сверяет библиотека, её замечания (`checksum-mismatch`, `section-page-skipped`
  и др.) теперь считаются повреждением. R2007: размер файла и копия заголовка, суммы страниц (библиотека их не
  сверяет). Лишние байты в хвосте не мешают. Программа, которая считает свои суммы иначе, по ним не судится: они
  учитываются, только если хоть одна сошлась. На 175 целых DWG ложных отказов нет.
- Повреждённый DWG не роняет процесс: `max_decompressed_bytes` = 32 размера файла + 256 МБ. 0.5.5 просила у системы
  151 ТБ сразу.
- Недокачанный DXF (нет закрывающего `EOF`), пустой файл и файл из нулей — та же ошибка.
- DWG старше R10 — `a DWG of version … is not supported`. 0.5.5 открывала такие пустым листом, хотя в них есть объекты.
- DWG с паролем — `the drawing is protected with a password` (по разделу `AcDb:Security`; настоящего файла с паролем в
  наборах нет).
- DXF, у которого запись пространства модели потеряла имя (`*U` в `example_r14.dxf`): имя получает блок, который
  раздел ENTITIES называет владельцем (группа 330). Видны все 67 объектов.
- Причину показывают карточка DWG и сообщение DXF, на языке приложения (`CoreMessages.whyNotOpened`).

**Запись (`cad_write.rs`).** 0.6.9 отказывается писать весь файл из-за одной записи чужой программы, которую формат не
вмещает. Такие записи не пишутся, `warnings` ответа их называет. До R2004 нет настоящих цветов и имён цветов:
цвет заменяется ближайшим из индекса, имя снимается (с ним 0.6.9 файл не пишет). Базовая точка блока при сохранении
обнуляется и в объекте BLOCK: писатель R12 берёт её оттуда, и блок сдвигался второй раз.

**Запись DWG больше не экспериментальная.** Пометка снята с экранов, README, описаний F-Droid и `docs/API.md`: строки
`ed_save_dwg`, `tip_save_dwg`, `ui_save_dwg_lang`, `ui_dwg_warn`, `tr_done_dwg`, `ui_readme_full` на четырёх языках. До
этого все 460 DWG, записанные ядром, прочитаны двумя посторонними программами: LibreDWG и libdxfrw (чтение LibreCAD).
Найдено и исправлено:
- чертёж R12 и старше пишется как DWG AutoCAD 2000: в R12 библиотека пишет не до конца, и LibreDWG находил в
  `example_r12.dxf` 10 линий из 1454;
- объект на слое, которого нет в таблице DXF, попадал в DWG на слой 0: запись слоя теперь создаётся при чтении;
- два объекта DXF с одним номером: рисуются и пишутся оба (`duplicate_handles.dxf`: терялось 19 объектов);
- две таблицы с одним номером, блок без имени: такой DWG программы не открывают;
- грани полисетки теряли слой и цвет; у линий DWG R13 и R14 была нулевая толщина вместо «по слою»; версия и углы
  источника света (LIGHT) из DXF.

Каждый DWG после записи читается обратно, объекты считаются: если их меньше, ответ `lossy_save`, файл не пишется.
Чтение обратно и запись вместе с открытием: 0,6 с на 40 000 линий и 2,0 с на 170 000.

Сверка: LibreDWG читает все 460 файлов, число объектов то же. 58 чертежей, которые AutoCAD записал и в DXF, и в DWG
(52 296 объектов): геометрия, слои и цвета нашего DWG из DXF те же, что в DWG AutoCAD. libdxfrw читает 428 из 460.
Остальные 32 — все DWG R2010: за заголовком библиотека пишет 8 нулевых байт, которых libdxfrw в этой версии не
допускает (LibreDWG их читает; четырём исходным DWG `SONSBEEK` libdxfrw отказывает так же). Сам AutoCAD не запускался.

**Цвета (`aci.rs`).** С 0.6.5 в библиотеке другие 192 цвета индекса из 256: четыре тёмных тона каждого оттенка стали
0,8, 0,6, 0,5 и 0,3 от полного вместо 0,65, 0,5, 0,3 и 0,15. Сверено с картинкой предпросмотра, которую AutoCAD 2018
сам записал в `2018/Dynblocks.dwg` (LibreDWG): у всех 21 цвета 10–249, которыми в чертеже что-то нарисовано, на ней
прежний тон, а двенадцати из новых тонов на ней нет. Поэтому таблица теперь своя, прежняя (она же у ezdxf, netDxf,
ACadSharp и LibreDWG); `tests/aci_palette_sync.rs` сверяет с ней палитру приложения.

**Рисунок (`scene_emit.rs`, `curve.rs`, `hatch_build.rs`).** Сверка габарита каждого объекта с ezdxf нашла ошибки,
которые были и с 0.5.5:
- дуга полилинии, если это не полукруг, шла с другой стороны центра и была другой длины;
- сплайн из нескольких участков начинался не с первой точки сети, кривая через точки была ломаной (и у края штриховки);
- блок с базовой точкой не в нуле стоял сдвинутым; размеры внутри блока и таблицы с готовым блоком не двигались
  вместе со вставкой; ячейки повёрнутого массива стояли неповёрнутыми;
- мультилиния рисовалась одной осевой, мультивыноска — без линий; дуга края штриховки по часовой стрелке — зеркально;
- точка с обратной нормалью отражалась (группа 10 у POINT — в мировых координатах);
- грань MESH больше чем с четырьмя углами терялась; `\U+00B0` в тексте показывался как `+00B0`.

Объект внутри блока разворачивается сам по себе, поэтому его части всегда носят его номер (`вставка/объект`), а
окружность при равном масштабе остаётся окружностью. `EntityType::explode` в 0.6 отвечает как команда EXPLODE AutoCAD;
где это не то, что видно на экране (выноска, маска, MESH, мультилиния), части берутся иначе — список в `parts_of`.

**Образцы и старые тесты.**
- `mep_sonsbeek_bg_water_gas_cv.json`: из 6530 примитивов 6458 те же до бита; 72 окружности из блоков стали `CIRCLE`
  вместо `POLY` из 73 точек. Точки старых ломаных лежат на новых окружностях с точностью 0,0001 радиуса.
- `dxf_open.rs`: `example_2000.dxf` и `example_2018.dxf` 1563 → 1570: +3 у мультивыноски (две линии и стрелка), +4 у
  мультилинии (две линии вместо осевой).
- `scene_wcs.rs`: точка с нормалью −Z остаётся на месте. `scene_hatch_table.rs`: блок таблицы стоит в её точке вставки.

| Проверка | Было | Стало |
| --- | ---: | ---: |
| DXF на 40 000 линий, открытие | 8,2 с | 0,16 с |
| DXF на 170 000 линий, открытие | 148 с | 0,72 с |
| Построение сцен всех файлов | 6,1 с | 2,6 с |
| Память открытого чертежа на 40 000 линий | 91 МБ | 24 МБ |
| Открыто файлов из 468 | 466 | 460 |
| Число объектов как в ezdxf, из 290 DXF | 282 | 283 |
| Сохранённый DXF строго читает ezdxf | 463 из 466 | 459 из 460 |
| `UNDEFINED_TEXT_STYLE` в сохранённых DXF, файлов | 17 | 0 |
| `INVALID_OWNER_HANDLE`, которых не было в исходном DXF, файлов | 18 | 15 |
| Отказ записи в DWG | 22 | 0 |
| Сохранить и открыть снова: та же картинка, DXF / DWG | 445 / 402 | 451 / 447 |
| Габарит как в ezdxf: вставки, LWPOLYLINE, сплайны, таблицы, мультивыноски | 206, 438, 0, 0, 0 | 232, 462, 26, 13, 16 |

- 460 против 466: шесть DWG версий R1.4–R9 раньше «открывались» пустым листом. Ни один файл, в котором был виден хоть
  один объект, не потерян; `example_2004.dxf` и `example_r14.dxf` открываются.
- Единственный DXF, который ezdxf строго не читает (`blockpolarstretchaction.dxf`), он не читает и в исходном виде.
- Повреждённые файлы ТЗ 4: 19 из 19 — ошибка. Копии 175 целых DWG по 99, 90 и 50 %: 520 из 525 — ошибка, пять
  открываются целиком (та же сцена до байта: отрезано не относящееся к чертежу). 2600 случайных повреждений 13 DWG и
  2000 повреждений четырёх DXF: процесс жив, не больше 26 МБ памяти; молча другой рисунок только у DWG R10 (27 из 200),
  в котором нет сумм.

**Проверено.** Ядро (`cargo test --profile ci --locked --features cli`): 527 тестов, 0 падений (было 488). Новые:
`damaged_files` 9, `scene_shapes` 6, `scene_blocks` 5, `save_formats` 8, `aci_palette_sync` 2, модули `curve` 4,
`cad_write` 4 и `cad_read` 1; без исправлений каждый падает на `main` или на простой замене библиотеки, кроме сторожевого
`a_whole_dwg_of_every_version_opens`: он следит, чтобы проверка не отказала целому файлу. `cargo clippy … -D warnings`,
сборка `--no-default-features` и `cargo check --target aarch64-linux-android` чисты. JVM: 345 тестов, 0 падений (было
339), из них 35 — настоящие экраны с настоящим ядром. `UnreadableFileScreenTest`: половина DWG, половина DXF и DWG
старой версии называют причину на экране, на языке приложения. Эти тесты шли без Gradle: `aapt2`, `kotlinc` 1.9.24,
Robolectric 4.14.1.

**Не проверено.** Сборка APK.

**Найдено, не сделано** (всё это было и с 0.5.5).
- Значения атрибутов вставок не рисуются: 50 видимых значений в 27 файлах.
- Стрелка выноски не берёт размер из стиля размеров.
- Из 13 DWG, картинка которых после записи другая, в 10 сплайн, правленный в AutoCAD, отличается на 0,05 единицы (в DWG
  самого AutoCAD те же числа); остальные — `valid_lineweights.dxf`, `2000/HatchEdges.dxf`, `2010/Leader.dxf`.

## 2026-12-22 — Эскиз и ответы (ТЗ 4, патч 4)

**Комната целиком.** У эскиза комната — это контур, а название, двери, окна и лестница лежат рядом отдельными объектами.
`with_parts` берёт их с контуром (`sketch_edit.rs`); дверь или окно считается своим, если его середина стоит у стороны
контура не дальше 300 мм и оно идёт вдоль неё (до 10°). На `sikkatu-p01.dxf` (два этажа, 12 помещений) каждое окно
попало ровно к одному помещению, каждая дверь — к одному или двум. Копия этажа 1 на этаж 3: 6 помещений, 6 названий,
5 дверей, 7 окон, одна входная дверь осталась.

**Название и `kind:`.** «Изменить текст» у подписи меняло слова, а `kind:` в XDATA оставался прежним: Sikkatu читал
«Кабинет» как гостиную. Теперь `kind:` идёт за словами, и копия подписи его не теряет.

**Лестница без чисел SikkatuCAD** измеряется по телу (`ifc_stair_body.rs`): горизонтальные грани вверх — проступи и
площадки. Дом `sikkatu-house-b.ifc`: 18 подъёмов по 0,1722 м, проступь 0,26 м, ширина 1,0 м — те же числа, что в его
`Pset_StairCommon`. Модель другой программы с винтовой лестницей (FZK-Haus): 15 подъёмов.

**Проверено с настоящим Sikkatu** (`main` `5d15fbc`): эскиз p01, в котором гостиную назвали кабинетом, кухню скопировали
рядом, а этаж 2 — на этаж 3, `sketch.read` прочёл: 19 помещений с верными видами, из находок одна, о лестнице с этажа 2
на 3. Ответ на лист `variants.dxf` из двух вариантов: `sheet.sha256` тот же, что у файла Sikkatu, `run` и `choice` ответа
`plan.apply` принял.

Фото со всеми восемью поворотами EXIF ложится прямо (проверено с настоящей графикой Android в Robolectric).

**Не проверено.** Настоящий PDF: `PdfRenderer` есть только на устройстве, в тестах его заменяет запасной.

## 2026-12-22 — чертёж показан и посчитан верно (ТЗ 4, патч 3)

База — `main` с патчами 5 и 4 (`22575d4`). Ошибки 18–21, 24–26 и 46 ТЗ 4. Версия и тег не меняются.

**Чертежи, ядро (`scene_emit.rs`, `attribs.rs`, `layout.rs`).**
- 19: невидимые в файле объекты (группа 60) не рисуются, в блоках, размерах и таблицах тоже. `2018/Dynblocks.dxf`: блоки
  `*U96`, `*U98`, `*U100` показывают 86, 23 и 4 объекта, как ezdxf.
- 20: вставка на замороженном слое гаснет целиком. Всё, что в ней, носит в сцене имя этого слоя, поэтому и возвращается
  вместе с ним. То же для слоя, замороженного в видовом экране листа. Выключенный слой гасит только свои объекты.
- 21: внешняя ссылка попадает в `unsupported` как `XREF`.
- Сверх списка: значения атрибутов рисуются (марки осей, штампы, номера дверей): 79 текстов в 44 файлах набора; в DXF у 44 с
  номером объекта в файле слова и место те же, что у ezdxf, остальные 6 — из файлов до R12, где номеров нет. Размер берёт
  свои цвет, толщину и слой там, где его блок говорит «по блоку»: раньше такие размеры были белыми.
- `pick_at` и `snap_at` принимают `hidden_layers`: слои, которых нет на экране, вместо выключенных в файле.

**Приложение.** 18: заливка, грань и точка рисуются своим цветом. 21: строка «Открыто: … Пока не показано: Картинка × 1, …».
25: касание и привязка видят то же, что человек, в том числе слой, который выключен в файле, а на экране включён. 26:
измерения — в единицах чертежа, до тысячной (`DrawingUnits`). 46: двоичный DXF открывается, строка `s0502` удалена.

**Числа IFC (`ifc_report.rs`).** Площади и объёмы — по граням тела, объём — после вырезания проёмов. Стена с ровным
верхом — длина на высоту; под скатом и кривая — по средней плоскости (объём на толщину). Кровля — по скату и в плане.
Помещение — по полу. `check_quantities.py` на FZK-Haus против IfcOpenShell 0.9.0: было 32 расхождения, осталось 12, все —
площадь прямых стен с угловым срезом (до 3 %: приложение считает наружную грань). `sikkatu-house-b.ifc`: расхождений нет.

| FZK-Haus | Было | Стало | IfcOpenShell |
| --- | ---: | ---: | ---: |
| `Wand-Ext-OG-3`, площадь без проёмов / с вычетом, м² | 33,868 / 32,868 | 19,266 / 18,481 | 19,266 / 18,481 |
| `Wand-Ext-ERDG-4`, объём, м³ | 9,477 | 6,605 | 6,605 |
| `Slab-033`, м² | 115,64 | 99,836 | 99,84 |
| `Dach-1`, по скату / в плане, м² | 0 | 82,561 / 71,5 | 82,56 / 71,50 |
| Помещение `7`, пол, м² | 0 | 107,16 | 107,16 |

В IFC, который пишет приложение, `NetVolume` и `NetArea` теперь тоже без проёмов, а `GrossVolume` и `GrossArea` — с ними.

**Образцы и старые тесты.** `mep_sonsbeek_bg_water_gas_cv.json`: у 48 линий размеров из 6530 примитивов толщина 0,13 мм
(по слою размера) вместо 0,25. `dxf_open.rs`: `example_2000.dxf` и `example_2018.dxf` 1570 → 1571 (+2 атрибута, −1
невидимая линия таблицы), `multi_insert_with_attribs.dxf` 100 → 103.

**Проверено.** Ядро: 546 тестов, 0 падений (было 538). Новые: `shown_right` 6, `ifc_quantities` 2; без исправлений падают
все восемь. `cargo clippy … -D warnings`, сборка `--no-default-features` и `cargo check --target aarch64-linux-android`
чисты. JVM: 435 тестов, 0 падений (было 427), новый `DrawingShownScreenTest`: строка «Пока не показано», двоичный DXF,
касание скрытого слоя, замер «2,354 м». 468 чертежей до и после: у 407 сцена та же до числа, у 53 разница только в
перечисленном выше, 8 не открываются, как и раньше.

**Не сделано.** Картинки, маски, допуски, лучи и бесконечные прямые называются, но не рисуются. APK не собирался.

## 2026-12-23 — Размеры и названия (ТЗ 4, патч 4б)

**Размеры по линиям** («Габариты»). Каждая линия файла получала число посередине, что бы под ним ни было, а чисел было
90, первых по порядку в файле: на `sikkatu-variants.dxf` они доставались одному плану из четырёх. Теперь место ищет
`SheetSizes`: короткие размеры ближе к линии, длинные дальше, число лежит вдоль своей линии и не ложится на другое
число, на название и на чужую размерную линию. Нет места — размера нет, он появится при приближении. Две стороны стены
измеряются один раз, пока на экране они стоят ближе 11 dp; равные линии рядом (стороны прямоугольника, ступени) — тоже.

Время раскладки одного кадра на сервере (JVM, экран 1300 × 800): `sikkatu-variants.dxf`, 921 объект — 0,1–3 мс, на
экране 24–96 размеров; 40 000 прямоугольников — 3–9 мс, их список строится один раз за 100 мс. На планшете не измерено.

**Числа.** В чертеже в миллиметрах размер от 100 пишется без долей (было `900,06` и `3980,2`), меньше 100 — до сотых.

**Ширина и высота** брались от показанного куска листа, а без него — из шапки файла: после «Показать» вариант дом
20 × 30 м становился «Ширина 13000». Теперь это границы самих объектов, и дуга занимает столько, сколько от неё
нарисовано, а не весь свой круг.

**Названия комнат.** Подпись файла растёт вместе с листом, и «Гостевая спальня» (`sikkatu-p01.dxf`) выходила за стену.
Название и площадь пишет приложение: буквы 9,5–15 dp при любом масштабе, длинное название в две строки, всегда внутри
комнаты. В файле подпись остаётся как была.

**Подложка.** После «Двигать картинку» (применить, отмена, «Назад») и после отказа ввести длину панель подложки
возвращается: раньше до «Задать масштаб» было три нажатия вглубь. Пока под листом есть картинка, «Подложка» стоит и в
первой панели «Инструменты».

**Проверено на Android после патча 4.** Эмулятор Android 12: PDF из трёх страниц листается, страница другого формата
ложится под лист. Планшет: два снимка с камеры, горизонтальный и вертикальный, лежат прямо, масштаб сходится.

## 2026-12-23 — Без замираний (ТЗ 4, патч 6)

Ошибки 29–33, 47–49, 51, 52 ТЗ 4 и копия несохранённых правок. Версия и тег не меняются.

**Кто кого ждёт (29).** Ядро держало один замок на все документы: пока агент рисовал картинку, экран ждал его на своём
потоке. Теперь у каждой сессии свой замок (`sessions.rs`), и его берёт только правка; чтение, картинка и запись файла
работают со снимком документа. Сессию, в которой работает запрос, никто не закрывает, чтобы освободить место: пока
заняты все четыре, открывается пятая, и лишняя уходит, когда запрос закончен. Приложение не спрашивает ядро на потоке
экрана: касания идут через `LiveAnswers`, и пока палец движется, нужна только последняя точка. Все тесты экранов
следят за этим сами (`ScreenTest`, `CadBridge.listener`).

**После правки строится только то, что она задела (31, 32).** Чертёж: версии документа делят между собой нетронутые
объекты, ядро сравнивает их адреса (`drawing.rs`) и отдаёт экрану перемену (`scene` с `keep` и `since`, только для
своего экрана). Модель: тела, кроме задетых, переходят в новую версию (`ifc_built.rs`), экран получает всё одним
ответом (`mesh_buffers` с `bundle`). Свою модель пишет `Keeper` на отдельном потоке: из записей, которые ждут,
делается последняя.

**Лист на экране (32).** `SheetIndex` отбирает объекты, которые видны. Когда их больше 10 000, лист рисуется на
отдельном потоке в картинку чуть больше экрана (`SheetPicture`), кадр показывает её и двигает за пальцем; размеры
такого листа раскладываются там же (`SheetSizer`).

| Один сервер, большие файлы | Было | Стало |
| --- | ---: | ---: |
| DXF 27,9 МБ, 170 000 объектов: линия на экране после правки | 3,3 с | 0,17–0,29 с |
| шагов отмены у него | 1 | 20 |
| кадр целого листа (настоящая графика Android в Robolectric) | 376–830 мс | 4–14 мс, резкий через 0,6 с |
| `Clinic_HVAC.ifc`, 27 МБ: тела после правки, ядро | 3,8–4,0 с | 19 мс |
| правка / отмена, ядро | 320–370 / 242–280 мс | 44–99 / 1,7 мс |
| сдвинутый элемент на экране | 4,3–4,5 с (сумма частей) | 0,3 с |
| `Duplex_MEP_20110907.ifc`, 18 МБ: тела после правки, ядро | 2,7–2,9 с | 12 мс |
| касание, пока агент просит картинку файла в 27 МБ | 4,9 с | поток экрана занят до 20 мс |
| панель «Тексты», 5000 текстов | 13,6 с | 0,1–0,3 с |

**Отмена (33).** Шаг чертежа считался в четыре размера файла, поэтому у большого DXF оставался один. Теперь считается
то, что правка на самом деле заменила (`own_bytes`).

**Правка, которая сорвалась (47).** Паника внутри правки возвращает документ к тому, что было до неё, и правка
отвечает `internal`.

**Списки (30, 48).** Строки «Текстов» и папки делаются по двадцать, следующие — когда до конца остаётся меньше экрана
(`GrowingRows`); в 3D раньше показывались только первые 300 текстов. Папку и поиск читает свой поток, папка
спрашивается одним запросом, поиск можно остановить.

**Опрос ядра (49)** идёт, только пока экран виден; при возвращении — сразу. **Два просмотра подряд (51)**: у каждого
своя копия файла в `cache/viewer/`. **Правка агента, которую не удалось прочитать (52)**: экран пробует снова, через
1, 2, 4 … 64 взгляда.

**Копия несохранённых правок (`Backups`).** Android может убрать программу из памяти без предупреждения. Через 3 с
после правки (у больших файлов позже, до минуты) и сразу, когда программа уходит с экрана, документ с правками пишется
в `no_backup/unsaved`. Android вернул экран сам — правки возвращаются молча; человек открыл файл или запустил
программу — она спрашивает. Сохранил или отказался — копии нет. Шаги отмены в копию не входят. Своим чертежам и
моделям она не нужна: они и так пишутся в свой файл после каждой правки. Модель, которая лежала поверх чертежа,
Android с возвращением главного экрана не поднимает: её правки программа предлагает сама.

**Проверено.** Ядро: 560 тестов, 0 падений (было 546); приложение: 494, 0 падений (было 456). Каждое исправление
снимали по одному: соответствующий тест падает (19 проверок). Эмулятор Android 12: чертёж 28 МБ открывается, лист идёт
за пальцем, линия появляется, копия в 33 МБ пишется; процесс убит в фоне — чертёж вернулся с линией; после остановки
программы она спрашивает о правках; папка читается через системный выбор папок, строки добавляются при прокрутке; в 3D
элемент удаляется.

**Попутно.** На листе (`layout`) линии «по блоку» берут толщину и тип линии вставки, как в модели.

## 2026-12-23 — Ведомость объёмов (ТЗ 4, патч 9) и выпуск 1.4.0

**Ядро: `takeoff` (`ifc_doc/ifc_takeoff.rs`).** Элементы, которые покупают и строят одинаково, — одна строка: вид, тип,
материал, размер, снаружи или внутри, система. Меряет их то же, что и «Сведения» (`ifc_report::report`), поэтому числа
двух экранов не расходятся. Размеры стен читаются один раз на модель, трасса участка не ищется.

- Дважды ничего не считается: плиты `IfcRoof` — это кровля, марши — лестница, слои стены — стена, сборка без своего тела
  — её детали. Молча ничего не пропускается: `unmeasured` — нет тела, `not_cut` — проёмы не вычтены, остальное — `other`
  с классом.
- Строка — сумма округлённых чисел своих элементов, вид — сумма строк: таблица сходится до последнего знака.
- Стропило может быть вырезано из доски поперёк (FZK-Haus): длина и сечение — по самой широкой грани и самым длинным
  рёбрам, а не по коробке. По коробке было 0,08 × 3,36 м, стало 0,08 × 0,16.
- Трассы других программ: в IFC2x3 вид даёт класс типа (`IfcPipeSegmentType`), номер в конце имени типа Revit
  (`Standard:744729`) отбрасывается. Гнутый воздуховод — труба с объёмом πr²L и поверхностью 2πrL + 2πr², длина — объём
  на площадь торца. Короткий прямоугольный воздуховод бывает выдавлен поперёк: где у него длина, говорят порты или
  записанная в файле длина, если она равна одной из трёх сторон. Диаметр — наружный, если номинального в файле нет.
- Площадь воздуховода — развёртка листа, без фальцев.

**Запас на отходы (`waste`, проценты).** Стоит рядом с измеренным и никогда его не заменяет. Добавляется к тому, чем вид
покупают (`bought_by`): стены, плиты и кровля — площадь и объём, колонны и балки — длина и объём, трубы — длина, окна и
двери — штуки, целиком по каждой строке. У помещений запаса нет. Начальные числа лежат в приложении (`TakeoffPrefs`):
бетон и кладка 5 %, то, что режут по размеру (кровля, отделка, стропила, листы, воздуховоды, кабели), 10 %, трубы 5 %,
штучное 0 %. С таких обычно начинают сметчики; это не норма, человек меняет их сам, и они остаются на устройстве.

**Таблица.** `Table` — листы, ячейки и формулы без формата; `Ods` и `Xlsx` пишут их без сторонних библиотек. Первым
предлагается открытый OpenDocument, третьим — CSV ядра. Листы: ведомость, «К закупке» (процент вида меняют в одной жёлтой
ячейке, остальное формулы), все элементы с фильтром и `GlobalId`.

**Сверка.**

| Что | С чем | Итог |
| --- | --- | --- |
| Объёмы 179 элементов `sikkatu-house-b.ifc` | IfcOpenShell 0.9.0 | расхождений нет (допуск 0,2 %) |
| Объёмы 71 элемента `AC20-FZK-Haus.ifc` | то же | расхождений нет |
| Длины 1548 участков `Clinic_HVAC.ifc` | длина, записанная Revit | 2578,48 и 2578,87 м, ни один не дальше 1 % |
| Длины 427 участков `Duplex_MEP_20110907.ifc` | то же | 338,87 и 338,88 м, ни один не дальше 1 % |
| Длины 231 участка `Duplex_Plumbing_20121113.ifc` | то же | 151,44 и 151,44 м, ни один не дальше 1 % |
| Площади 15 помещений дома `house-b`, выпуск Sikkatu `e0fdf11` | `NetFloorArea` | 191,217 и 191,225 м² |

Своей ведомости у Sikkatu ещё нет, сравнить можно только помещения. Разница 0,008 м² — округление и два холла: Sikkatu
пишет 20,30 м², тело помещения в том же файле — 20,295 (как и у IfcOpenShell). `Clinic_HVAC.ifc` (27 МБ, 3967 элементов):
2,5 с вместе с открытием на двух ядрах сервера; на планшете не мерялось.

`.ods` проверен по схеме ODF 1.3 (`odfvalidator` 0.12.0): ошибок и замечаний нет. Обе таблицы открыты в LibreOffice: ошибок
в формулах нет, пересчёт даёт те же числа, новый процент и новая площадь доходят до сумм «К закупке».

**Выпуск.** versionName 1.4.0, versionCode 16, `changelogs/16.txt` на четырёх языках (en-US 438, ru-RU 446, es-MX 442,
zh-CN 180 знаков), рецепт F-Droid на `v1.4.0`, раздел 1.4.0 в `CHANGELOG.md` (всё после 1.3.5: PR #51–#60 и этот патч),
строка о ведомости в описаниях F-Droid и README.

**Проверено.** Ядро: 571 тестов, 0 падений (было 560). JVM: 501 тест, 0 падений (было 494). `cargo clippy … -D warnings`,
сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты.

**Не сделано.** Арматура считается штуками, цен нет. APK здесь не собирался, на планшете и в самом Excel ведомость не
открывалась.

## 2026-12-23 — Постоянная подпись APK (в выпуске 1.4.0)

APK выпусков 1.3.4 и 1.3.5 скачаны и проверены `apksigner`: оба отладочные (`application-debuggable`), сертификат `Android
Debug`, но разный — `c1031974…` и `203ab39a…`. Каждая машина CI делала себе ключ заново, поэтому ни одна версия не
ставилась поверх прежней.

- Ключ делает `tools/make_signing_key.sh` на устройстве владельца репозитория, один раз: RSA 4096, PKCS #12, случайный
  пароль. Он уходит в секреты GitHub и в папку для копий владельца. В репозитории только отпечаток сертификата.
- Подписывает отдельное задание `sign` (`.github/sign-apk.sh`): на его машине не собирается и не запускается чужой код,
  ключа нет ни у Gradle, ни у `cargo`. Чужой сертификат — ошибка. В копии репозитория без ключа задание проходит без APK.
- Для людей теперь сборка `release`, та же, что проверяется для F-Droid. Отладочный APK остаётся в CI для проб.

**Проверено здесь** с `apksigner` 0.9 и заменой `gh`: подписаны настоящие APK 1.3.4 и 1.3.5, у обоих подписи v2 и v3 и
один сертификат, выравнивание цело. Отказы: нет прав у `gh`, GitHub не взял секрет (повтор берёт тот же ключ), ключ на
другом устройстве, нет одного секрета, нет обоих, нет отпечатка, чужой ключ. Невыровненный APK выравнивается.
`shellcheck` чист, `actionlint` нового не находит.

**Первый прогон на GitHub** подписал APK и упал на сверке: отпечаток искался в тексте `apksigner` по словам `Signer #1`, а
Android Build Tools 37 пишут `V3.0 Signer:`. Теперь текст не читается. Сертификат берётся из самого ключа до подписи, а
после неё его байты ищутся в готовом APK. Проверено на трёх `apksigner`: 31.0.2 из Ubuntu и собранных из исходников
`android-16.0.0_r1` и `android-17.0.0_r2`; старый скрипт на последнем падает так же, как в CI, новый проходит. APK с чужой
подписью, неверный пароль и чужой ключ по-прежнему ошибка.

**Не проверено.** Сам прогон GitHub Actions и установка поверх на планшете: первый раз это покажет 1.4.0 → следующая
версия или две сборки 1.4.0 подряд.

## 2026-12-23 — Сравнение выпусков (ТЗ 4, патч 11)

**Ядро: `compare`.** Сеанс запроса — новый выпуск, `with` — старый: другой сеанс, файл или тот же файл, как он лежит на
диске. Ответ — правки, а не элементы: одна правка — одна запись, а то, что из неё следует, стоит под ней в `with`.

**Модели (`ifc_doc/ifc_compare.rs`).** Элемент узнаётся по `GlobalId`, затем по тому же телу на том же месте, затем по
классу и имени, если с ними остался один. Сравнивается то, что элемент собой представляет: свойства, тип, материал, этаж,
тело в мировых координатах. Номера строк файла и наборы, записанные заново, не считаются. Под правку уходят:

- всё, что сдвинуто на то же самое; двери и проёмы своей стены; части крыши и лестницы;
- стены, балки и трубы, у которых сдвинулся только конец; помещения, плиты и отделка рядом с правкой с другим контуром;
- куски стены, которую разрезали или срастили с соседней: Sikkatu при этом даёт новые номера;
- одно и то же изменение у многих элементов (свойство всем стенам).

**Чертежи (`compare.rs`).** Сравнивается начерченное, а не запись в файле, поэтому DWG и DXF одного чертежа одинаковы.
Объект узнаётся по handle, пока у большинства общих handle тот же объект. Программа, которая пишет чертёж заново, раздаёт их
с начала; тогда объект узнаётся по месту, по `GlobalId` в XDATA `SKT` или по своей форме неподалёку, и сдвиг, общий для
многих, важнее ближайшего. Правка — это место: общий сдвиг, линии, которые за ним потянулись, начерченное и стёртое рядом.
Листы сравниваются по своим объектам, слои — по таблице.

**Экран (`CompareActivity`).** Кнопка «Сравнить выпуски» есть в «Инструментах» чертежа и в «Правке» 3D. Второй выпуск —
файл той же папки обмена, недавний, любой другой или тот же файл без несохранённых правок. В одной картинке новое зелёное,
убранное красное (в чертеже пунктир, в модели прозрачное тело), изменённое жёлтое, остальное бледное; «Было» и «Стало»
показывают каждый выпуск отдельно. Касание строки ведёт к месту, касание места — к строке. Открытый документ только
читается. Изменившиеся помещения сказаны словами и не закрашены: они закрыли бы дом.

**Сверка.**

| Что | С чем | Итог |
| --- | --- | --- |
| Дом Sikkatu (`e0fdf11`) до и после `arch.move_wall` одной стены, стены `wal-15`, `wal-16`, `wal-17` | вручную | одна запись каждый раз: стена, под ней 6–10 следствий |
| То же, наружная стена `wal-1` | вручную | две записи: стена с 13 следствиями и крыша, которая стала из двускатной плоской |
| Шесть правок `AC20-FZK-Haus.ifc` | `ifcdiff` 0.9.0 | наборы добавленного, убранного и изменённого совпали, кроме стен с новым или исчезнувшим проёмом: у нас о них говорит окно |
| Те же четыре выпуска Sikkatu | `ifcdiff` 0.9.0 | 207–209 «изменённых» из-за наборов свойств под новыми номерами; у нас 4–13 |
| 439 чертежей DWG и DXF и их копии, сохранённые в DXF | сами с собой | 432 одинаковы; 7 копий приложение и рисует иначе (тела ACIS, старые полилинии с шириной и внутри блоков, вставки листа, перевод строки) |

`Clinic_HVAC.ifc` (27 МБ, 3974 элемента) с одним сдвинутым участком: 9,8 с вместе с открытием обоих файлов на двух ядрах
сервера, одна запись. Чертёж из 6375 объектов: 0,1 с. На планшете не мерялось.

**Проверено.** Ядро: 582 теста, 0 падений (было 571). JVM: 509 тестов, 0 падений (было 501). `cargo clippy … -D warnings`,
сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты.

**Не сделано.** Сравниваются два выпуска, а не цепочка; сохранить список правок файлом нельзя. Отверстие, прорезанное в
стене, названо самим проёмом или окном в нём, а не стеной. APK здесь не собирался, на планшете экран не открывался.

## 2026-12-23 — Круги из отрезков

Владелец увидел в `SONSBEEK-BG Water+Gas+CV.dwg`, что круг выбирается отрезками по 4 см. Файл читается верно: LibreDWG на
том же handle `96E` показывает тот же `LINE` с теми же концами, а настоящие `CIRCLE`, их 33, остаются кругами. Программа, которая
делала чертёж, записала остальные круги короткими отрезками и округлила углы примерно до 2 мм.

- `line_circles` (`line_circles.rs`) находит такие круги: отрезки одного слоя и вида идут конец в конец, поворачивают в одну
  сторону и возвращаются к началу, углы лежат на окружности. Годится и одна замкнутая полилиния от 20 сторон. Отрезков нужно от
  12; от 8 до 11 — только если в чертеже есть круг крупнее из 12 и больше: восьмиугольник может быть и восьмиугольником.
- Эллипс, круг со срезанной стороной, половины на разных слоях и незамкнутая цепочка кругом не считаются.
- Касание (`pick_at`) отдаёт у отрезка весь круг: центр, диаметр, отклонение углов. На экране выделяется круг целиком, «Только
  этот отрезок» оставляет прежний выбор.
- `make_circles` заменяет отрезки одним `CIRCLE` на том же слое, того же цвета, типа и толщины линии; можно сразу все. Это
  один шаг отмены. Сам файл без команды человека не меняется.

| Чертёж | Кругов из отрезков | Отрезков в них | Настоящих кругов |
| --- | --- | --- | --- |
| `SONSBEEK-BG Water+Gas+CV.dwg` | 88 | 1704 | 33 |
| `SONSBEEK-V1 Water+Gas+CV.dwg` | 118 | 2064 | 0 |
| `SONSBEEK-BG Rio+MV+Hwa.dwg` | 74 | 1220 | 0 |
| `SONSBEEK-V1 Sparingen.dwg` | 0 | 0 | 15 |

В 447 чертежах LibreDWG и ezdxf ложных находок нет. Поиск идёт один раз на версию чертежа, при первом касании отрезка: 200 тысяч
отрезков горизонталей — 0,5 с на сервере, эти чертежи — доли секунды.

**Попутно.** Число, которое округляется до нуля, пишется «0», а не «-0» (`DrawingUnits.number`).

**Проверено.** Ядро: 587 тестов, 0 падений (было 582). JVM: 511 тестов, 0 падений (было 509). `cargo clippy … -D warnings`,
сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты.

**Не сделано.** Дуги из отрезков и круги внутри блоков не собираются. Самые мелкие кольца из 8 отрезков (знаки
градуса, винты) находятся не все. APK здесь не собирался, на планшете экран не открывался.

## 2026-12-23 — Кнопки 3D и раскраска (ТЗ 4, патч 7)

**Что видно: панель «Вид».** Этажи и виды элементов выключаются глазом, «Только» оставляет один; один элемент можно скрыть
или оставить один. Виды те же, что в ведомости: слой стены — стена, марш — лестница. Модель при этом не меняется и ядро не
спрашивают: у каждого элемента одна точка в текстуре вида (`LookTable`, `uLook`), геометрия остаётся в видеопамяти. То,
что просят показать (программа, находка, новый элемент, «Наибольшее»), показывается, даже если было скрыто или срезано.

**Цвет по числу (`scale.rs`, `ifc_doc/ifc_look.rs`).** Число берётся из свойства или количества в файле, из размера,
который меряет ведомость (`measure:`), или приходит с запросом (`values`). Запрос `paint` отвечает цветами без картинки,
`color_options` — чем модель можно раскрасить; `view` и `show` понимают то же самое.

- Ступеней несколько, с круглыми границами; граница принадлежит нижней ступени: при пределе 1 балка ровно с 1,0 — в норме.
  До семи разных чисел — у каждого свой цвет. Если больше 70 % попали в одну ступень, границы идут по самим числам.
- С пределом ступени — 0,5, 0,7, 0,9 и 1,0 от него: синие, жёлтая у предела, красная выше. Свойство, которое по имени
  говорит о нагруженности (`Utilization`, `DCR` и другие), предлагается первым и получает предел 1 (100, если это проценты).
- Больше — всегда темнее, и ступени различимы тем, кто не видит красного или зелёного: это проверяют тесты `scale.rs`.
- Элементы без числа — тень: сквозь них видно балку внутри стены. Их можно сделать серыми или убрать.
- Длины, площади и объёмы — в метрах, в каких бы единицах ни был файл.

**Легенда.** Касание ступени оставляет цвет только ей; «123» пишет числа на элементах, большие первыми, и ни одно не
лежит на другом; «Наибольшее» ведёт к элементу; границы и предел меняются; таблица раскрашенных элементов сохраняется в
`.ods` или `.xlsx`. На телефоне легенда сворачивается касанием заголовка.

**Разрез (`raster/clip.rs`, `CutPlane`).** Плоскость любого направления: по стене, плите или скату, которых коснулись,
вдоль или поперёк дома — по направлению его стен, а не по осям файла. Работает вместе с сечением по высоте (в ядре до трёх
плоскостей сразу), срез закрыт, у стен видны слои. Касание, измерения и числа не видят срезанного. Высоту сечения можно
выбрать по этажу: метр над полом, на уровне окон.

**Откуда берётся нагруженность.** Программа не считает нагрузки, она красит посчитанное. Расчёт пишет в модель свойство
`Utilization` (`IfcRatioMeasure`, 1,0 — предел) в набор `SKT_Analysis` или присылает числа запросом `show`; оба способа
описаны в `docs/API.md`, *Results of a calculation*. Другие имена и числа других программ тоже понятны. В Sikkatu расчёта
пока нет, поэтому проверка шла на её доме `sikkatu-house-b.ifc` с пробными числами, а не с результатами расчёта.

| `Clinic_HVAC.ifc`, 27 МБ, 3966 элементов на экране, два ядра сервера | |
| --- | ---: |
| скрыть этаж или вид элементов, оставить одну ступень | ядро не участвует |
| цвета по этажам / по свойству | 5–6 / 33–149 мс |
| список свойств, по которым можно раскрасить | 0,5–0,7 с, потом 0,2–0,3 с |
| цвета по размеру, который меряет ядро | 1,5–2,1 с |
| готовые тела модели для экрана: было / стало, вместе с этажами и видами | 23 / 63–99 мс |

**Сверка.** Суммы длин, площадей и объёмов по шкале и в ведомости совпали до последнего знака ведомости на трёх моделях
(`Clinic_HVAC.ifc`, `AC20-FZK-Haus.ifc`, `sikkatu-house-b.ifc`), например 2578,48 м в 1548 участках.

**Проверено.** Ядро: 606 тестов, 0 падений (было 587). JVM: 538 тестов, 0 падений (было 511). Двенадцать мест кода портили
по одному или вместе: на каждое падает свой тест. `cargo clippy … -D warnings`, сборка `--no-default-features`,
`cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и `tools/sync_readme.py --check`
чисты. Эмулятор Android 12 с настоящим OpenGL ES 3, планшет и телефон: раскраска, ступень, числа, «Наибольшее», разрез
вместе с сечением, разрез по скату, вид агента и экран «Сравнить выпуски», который рисует тем же видом.

**Не сделано.** Настоящих результатов расчёта ещё не было. Скорость на большой модели на планшете не мерялась.

## 2026-12-23 — Дуги из отрезков, круги в блоках, список правок таблицей

Доделано то, чего не было в двух прошлых патчах.

- **Дуги.** `line_circles` находит и дуги: повороты труб, петли тёплого пола, половины кругов. Отрезки идут конец в конец с
  одинаковым поворотом, углы лежат на окружности, а дальше линия идёт прямо или кончается. Отрезков нужно от 8; от 5 до 7 —
  только в чертеже, где из отрезков сделаны и круги. Кривая, которая гнётся неровно (горизонталь, часть эллипса, спираль),
  дугой не считается, и кусок её тоже.
- **Округление узнаётся из чертежа.** Половина уверенных кругов отклоняется не больше, чем на `noise`; у остальных кривых
  допуск берётся от неё, а не от радиуса. Поэтому нашлись мелкие кружки по 8–11 отрезков, у которых углы сдвинуты на десятую
  радиуса. Отрезок в 2 мм, который остаётся от округления между двумя соседними, тоже входит в кривую.
- **Концы дуги** остаются там, где были концы отрезков: труба, которая от них идёт, не отрывается. Для этого из двух окружностей
  почти одинаковой точности берётся та, что проходит через оба конца.
- **Блоки.** Кривые ищутся и внутри блоков. `make_circles` с `block` меняет сам блок, все его вставки сразу. На панели
  вставки стоят имя блока и кнопка с числом таких кривых. `get` отдаёт у вставки `block`.
- **Список правок** на экране «Сравнить выпуски» сохраняется таблицей `.ods` или `.xlsx`: номер правки, вид, объект, что
  изменилось, `GUID` или метка. Под правкой стоят объекты, которые изменились из-за неё, с тем же номером.

| Чертёж | Кругов | Дуг | Отрезков в них | Было кругов |
| --- | --- | --- | --- | --- |
| `SONSBEEK-BG Water+Gas+CV.dwg` | 102 | 179 | 3616 | 88 |
| `SONSBEEK-V1 Water+Gas+CV.dwg` | 137 | 177 | 4061 | 118 |
| `SONSBEEK-BG Rio+MV+Hwa.dwg` | 74 | 26 | 1388 | 74 |
| `SONSBEEK-V1 Sparingen.dwg` | 0 | 0 | 0 | 0 |

Из 447 чертежей LibreDWG и ezdxf кривые нашлись только в `Dynblocks` (DWG и DXF): 71 круг и 122 дуги внутри блоков с машинами,
болтами и сантехникой; наложенные на отрезки картинки просмотрены. 400 случайных плавных кривых: ни одной дуги. Одна из
пяти проверенных парабол (45°, отклонение 0,05 % радиуса) принята за дугу. 200 тысяч отрезков горизонталей: 0,4 с на сервере,
по-прежнему один раз на версию чертежа.

**Попутно.** В `README` на русском, китайском и испанском добавлены пункты о сравнении выпусков и о кругах: в прошлых патчах они
были только на английском.

**Проверено.** Ядро: 611 тестов, 0 падений (было 606). JVM: 541 тест, 0 падений (было 538). `cargo clippy … -D warnings`,
сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты.

**Не сделано.** Отрезки, из которых кривая собрана с разрывами, и кривые в блоках внешних ссылок не ищутся. APK здесь не
собирался, на планшете не открывалось; таблица правок в LibreOffice и Excel не открывалась.

## 2026-12-23 — Дуги находятся, что бы ни было сделано раньше

Владелец нажал на поворот петли тёплого пола (`93E` в `SONSBEEK-BG Water+Gas+CV.dwg`), и панель сказала «Линия», хотя другие
повороты там дугами стали. Причина: сколько чертёж округляет, поиск узнавал только по кругам из отрезков, которые в нём ещё
остались. Круги сделали настоящими, и мерить стало нечем: допуск стал строже, а дуги из 5–7 отрезков пропали совсем.

- **Округление узнаётся из самих линий.** Программа, которая пишет чертёж как для плоттера, ставит все концы линий на одну
  сетку: в `SONSBEEK` шаг 2,08 мм. Сетку видно по сдвигам концов, какие бы кривые ни были уже сделаны. Сетка человека,
  который чертит круглыми числами, сюда не попадает: у неё нет линий в один, два и три шага.
- **Без сетки и без кругов** то же говорят дуги: хотя бы три, у которых углы лежат точно.
- **Общий угол.** Два кольца, которые проходят через одну точку, уводили поиск друг в друга. Теперь, когда одно найдено, второе
  ищется ещё раз.

| Чертёж | Кругов | Дуг | Отрезков в них | Дуг после того, как круги сделаны: было | стало |
| --- | --- | --- | --- | --- | --- |
| `SONSBEEK-BG Water+Gas+CV.dwg` | 104 | 180 | 3647 | 60 из 179 | 180 из 180 |
| `SONSBEEK-V1 Water+Gas+CV.dwg` | 138 | 179 | 4088 | 63 из 177 | 179 из 179 |
| `SONSBEEK-BG Rio+MV+Hwa.dwg` | 75 | 26 | 1400 | 4 из 26 | 26 из 26 |

Проверено и в другом порядке: сделаны круги от 12 отрезков; круги и девять дуг из десяти; всё, кроме двух дуг. После записи в
DWG и открытия остальные каждый раз находятся все. Что поиск ещё оставляет в этих трёх чертежах, просмотрено на картинках: это
буквы и цифры, начерченные отрезками. В остальных чертежах LibreDWG и ezdxf числа прежние (`Dynblocks`: 71 и 122), 400 плавных
кривых дуг не дали.

**Проверено.** Ядро: 614 тестов, 0 падений (было 611). JVM: 541 тест, 0 падений. `cargo clippy … -D warnings`, сборка
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты.

**Не сделано.** Скругления из трёх-четырёх отрезков за дуги не считаются: в этих чертежах так начерчены буквы. APK здесь не
собирался, на планшете не открывалось.

## 2026-12-23 — Пересечения и проверка по IDS (ТЗ 4, патч 12)

**Пересечения: `clash` (`ifc_doc/ifc_clash.rs`, `solids.rs`).** Трубы, воздуховоды и лотки против балок, колонн, стен, дверей и
друг друга, в одной модели или между двумя.

- **Касание — не пересечение.** Допуск 5 мм — это сдвиг, а не глубина: если тела расходятся от сдвига на 5 мм, они лежат рядом.
  Поэтому труба сквозь стенку двутавра в 6 мм находится, а панель вплотную к стене — нет.
- **Сдвиги, при которых тела касаются,** находятся сразу для всего направления: пара треугольников даёт отрезок сдвигов,
  объединение отрезков и есть занятое место. Отсюда и глубина, и «опустить на 170 мм».
- Тела труб многие программы пишут россыпью граней. Замкнутость считается по рёбрам, а «внутри» решает большинство из 15 точек.
- **Одна прямая трасса — одна запись** (`groups`) со всем, что она задевает, и со сдвигами вниз, вверх и вбок (`moves`) до 1 м.
  После сдвига остаётся 20 мм во все стороны, проверяется всё вокруг, и другие трассы тоже. Перекрытие, потолок и стена вдоль
  трассы сдвиг останавливают, стена поперёк получает новый проём (`openings`).
- Вырезанные проёмы, фитинги своей трассы, изоляция и стык двух воздуховодов пересечением не считаются.
- `model_check` получил код `run_through_structure`. Если в модели нет трасс или нет каркаса, тела ради него не строятся.
- Принятое место — закрытое замечание BCF: и список, и другая программа знают, что так задумано.

**Требования: `ids_check` (`ids.rs`, `ifc_doc/ifc_ids.rs`, `xml.rs`, `xsd_regex.rs`).** IDS 1.0 целиком: шесть видов требований,
списки, границы, длина, шаблоны XML Schema, единицы. Ошибка в самом файле называется со строкой. К каждой группе
элементов, которым чего-то не хватает, прилагается правка (`fix`), приложение вписывает значение сразу всем.

- Свой разбор XML и шаблонов вместо двух библиотек: в шаблоне XML Schema `^` и `$` — обычные знаки, а `\i`, `\c`
  и вычитание наборов в `regex` не разобрать. Новых библиотек в сборке нет: `unicode-properties` уже была в ней через
  `rustybuzz`.
- «Базовая проверка дома» — такой же файл IDS, который собирает приложение; его можно сохранить и отдать проектировщику.
- Официальные случаи скачивает `fetch_samples.py` (папка `ids_cases`), в репозитории их нет: у них своя лицензия.

**Экраны.** Кнопки «Пересечения» и «Требования (IDS)» стоят в правке 3D после «Проверить модель». Общая основа с экраном
«Сравнить выпуски» вынесена в `PictureListActivity.kt`; `CompareActivity.kt` переписан на неё, поведение то же.

**Сверено с IfcOpenShell 0.9.0 (допуск 5 мм).**

| Модели | Что с чем | Наша | IfcOpenShell | Общих |
| --- | --- | --- | --- | --- |
| Clinic HVAC × Structural | трассы и каркас | 714 | 718 | 701 |
| Clinic HVAC × Structural | трассы, стены и плиты | 26 | 25 | 25 |
| Clinic Plumbing × Structural | трассы и каркас | 308 | 317 | 303 |
| HB_Nuts × BERNTS | трассы и каркас | 7 | 5 | 5 |
| Duplex MEP × A | трассы и каркас | 1 | 1 | 1 |
| Duplex MEP × A | трассы, стены и плиты | 717 | 712 | 705 |

Разница просмотрена по одному: у IfcOpenShell лишние расходятся от сдвига в 5 мм или только касаются; наши лишние — настоящие
проходы, общий объём измерен (141 и 49 см³ сквозь стенки в 8 мм). При допуске 0 в HVAC × Structural найдены все 718 их мест.

**Сдвиги проверены делом.** Clinic HVAC × Structural: 714 мест — это 189 трасс, у 144 есть свободный сдвиг не дальше метра. Все 144
сделаны так, как их делает приложение: каждая трасса освободилась, общее число каждый раз стало меньше, после отмены
снова 714. Отдельно все 225 предложенных сдвигов проверены чужой программой (FCL): ни один не задевает каркас.

**IDS.** Официальные случаи buildingSMART: 334 из 334. 12 файлов-примеров на двух моделях: 76 требований из 76 совпали с IfcTester
0.9.0 до элемента.

**Время на сервере с двумя ядрами.** Clinic HVAC × Structural (46 МБ двух файлов) — 13 с вместе с открытием, Clinic Plumbing ×
Structural (75 МБ) — 63 с: почти всё уходит на тела, для открытой модели они уже построены.

**Попутно.** Ключ «только чтение» больше не пишет замечания через `as_notes`: раньше `model_check` и `mep_check` это позволяли.

**Проверено.** Ядро: 642 теста, 0 падений (было 614). JVM: 547 тестов, 0 падений (было 541). `cargo clippy … -D warnings`, сборка
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`,
`tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Новые экраны просмотрены на картинках без самой
модели, обе таблицы открыты в LibreOffice (`.ods` и `.xlsx`).

**Не сделано.** Сами проёмы в балках приложение не режет: оно говорит место и высоту для расчётчика. Правки нет там, где нет такого
действия в приложении (материал, классификация, часть целого). APK здесь не собирался, на планшете не открывалось, в Excel
таблицы не открывались.

## 2026-12-23 — Инструменты 2D (ТЗ 4, патч 8)

**Инструменты.** Обрезать, удлинить, скруглить угол, снять фаску, параллельная линия, растянуть, отразить по линии пальца, размер
объекта, выбрать несколько, найти и заменить текст, сосчитать блоки. Кнопки стоят сразу в «Инструментах», а не под рисованием:
чужой чертёж чаще правят, чем рисуют.

- **Сначала видно, потом сделано.** Пока палец на листе, красным показано, что уйдёт, зелёным — что появится; то же ядро
  (`preview`) потом и делает. Палец поднят — правка есть, карточка остаётся для следующей.
- **Одно движение — много линий.** Обрезка и удлинение берут всё, через что прошёл палец, одной правкой.
- **Лупа.** Палец закрывает то место, в которое целится. Через 130 мс в углу появляется окошко, где оно втрое крупнее; она
  же работает при рисовании, замерах и переносе. Перо и мышь ничего не закрывают, для них её нет. Выключается в «Виде».
- **Круглые числа.** Палец даёт число, которое написал бы человек (400, а не 397,216), точка чертежа — своё точное.
- **Много объектов.** Рамка слева направо берёт то, что внутри, справа налево — всё, чего коснулась; долгое касание начинает
  выбор с объекта под пальцем. Действие над всеми — один шаг отмены.

**Ядро.** `plane_curves.rs` держит отрезок, дугу, эллипс и сплайн одним видом, `outline.rs` раскладывает на них объекты. На этом
стоят `modify.rs` (обрезка, удлинение, соединение), `corner.rs`, `parallel.rs`, `stretch.rs`, `group.rs`, `words.rs` и
`dim_new.rs`. Объект остаётся собой: у обрезанной полилинии те же handle, слой, ширины и дуги, у сплайна та же степень.
Обрезает и то, что внутри блока, но сам блок не режется. Заблокированные слои не меняются, и сказано, сколько объектов на них.

- **Параллельная полилиния** не пересекает сама себя: лишние петли убраны, узкое место смыкается, из одного контура может выйти
  два.
- **Размер** берёт длину, радиус, диаметр, длину дуги, угол и расстояние из самих объектов. Стиль берётся из чертежа, если его
  буквы видны при таком размере листа. С размером пишется его рисунок: программы, которые рисуют размер по блоку, его видят.
- **Замер старых полилиний.** `POLYLINE` с дугами и сглаживанием, эллипс и сплайн меряются по кривой, а не по вершинам.

**Попутно найдено и исправлено.**

- Размер из AutoCAD после переноса, поворота и копирования стоял на экране на старом месте: рисунок в его блоке не менялся.
- Копия трёхмерной полилинии или блока с атрибутами теряла части при записи в DWG: их номера повторяли номера исходных.
- Дуга эллипса, которая проходит через ноль, рисовалась с другой стороны.
- DXF старше R12 записывался с версией `UNKNOWN`, и другие программы его не открывали. Теперь это AutoCAD 2000, как и DWG.

**Сверка.** На 60 чертежах LibreDWG и ezdxf и на `mep_dwg` сделано 336 правок этими инструментами. После каждой чертёж записан в
DXF и DWG и открыт снова: число объектов каждого вида и сумма длин те же, проверка `ezdxf` новых ошибок не находит. Размеры всех
видов посчитаны и `ezdxf`: числа совпали.

| `big.dxf`, 28 МБ, 170 тысяч объектов, два ядра сервера | мс |
| --- | --- |
| Показать обрезку / удлинение / скругление | 21 / 40 / 12 |
| Обрезать | 33 |
| Сдвинуть / удалить 20 тысяч объектов | 79 / 112 |
| Найти текст в 18 тысячах мест / заменить | 231 / 58 |

**Проверено.** Ядро: 674 теста, 0 падений (было 642). JVM: 563 теста, 0 падений (было 547). `cargo clippy … -D warnings`,
сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check` чисты. На эмуляторе Android 12 в размере планшета и телефона пройдены обрезка, скругление,
параллельная линия, растягивание, размер, зеркало, выбор рамкой, замена текста и счёт блоков.

**Не сделано.** Сплайн обрезается, но не удлиняется; параллельной линии у сплайна и эллипса нет. Обводка выбранного текста уже
самого текста, если шрифт экрана шире того, что посчитало ядро: так было и раньше. На планшете не открывалось.

## 2026-12-24 — Выпуск 1.4.1

Версия 1.4.1 (17): патчи 7, 8, 11 и 12 ТЗ 4, круги и дуги из отрезков. Список для людей — в `CHANGELOG.md`, он же текст выпуска
на GitHub. Краткие тексты и описания для F-Droid обновлены на четырёх языках.

Первый выпуск, который ставится поверх прежнего с тем же ключом. Проверить на планшете: APK из CI ставится поверх 1.4.0 без
удаления, чертежи из `Drawings/` остаются.

## 2026-12-24 — Нагрузки дома из SIKKATU

SIKKATU с PR 4.3 пишет рядом с моделью второй файл: `model.loads.json` рядом с `model.ifc` (формат `sikkatu-loads`, версия 1). Приложение
находит его само и показывает поверх модели: кто сколько несёт, что где лежит и каким путём вес уходит вниз до свай.

**Ядро.** `loads.rs` читает файл и держит его в сеансе, `ifc_doc/ifc_loads.rs` ставит его на модель, `layer.rs` — общий слой «поверх
модели»: сплошные тела, прозрачные, линии и подписи. О нагрузках слой ничего не знает: результаты расчёта (перемещения, усилия,
реакции) лягут в него же.

- **Ничего не пересчитывается.** Сочетание и выключенные загружения — это множители, число на экране — `sum kn[i] * factors[i]`. Доля
  сваи считается без коэффициентов: запас уже есть в допустимом.
- **Рисунок один на всех.** Те же треугольники идут в картинку `view` и, форматом `SKLY`, в 3D приложения. Подписи приходят и словами
  файла, и числами: приложение говорит на своём языке.
- **Файл ищется при каждом запросе** по имени модели и перечитывается, когда он изменился: SIKKATU может выпустить его, пока модель
  открыта. У копии с правками (`NAME.edited-2.ifc`) нагрузки дома, из которого она сделана.
- **Своя ли это модель,** видно по `model.sha256`: `same`, `changed` (правили после открытия), `other`. Экран говорит об этом сразу под весом
  дома. Там же: чего из файла нет в модели, сходится ли сумма на сваях, есть ли нагрузки незнакомого вида.
- **Часть дома выбирается по высоте,** а не по этажу элемента: балки под кровлей в файлах SIKKATU записаны на верхний этаж.
- **Прозрачные слои друг на друге.** Если рисовать треугольники по расстоянию до середины, большой пол под комнатами выходит
  пятнами. Лежащее идёт по высоте, а по расстоянию — только то, что стоит между двумя плоскостями.
- То, что бледно, ничего не закрывает: струи и слои видны сквозь стены, как в картинке `view`.

**Приложение.** Кнопка «Нагрузки» внизу 3D видна, когда рядом с моделью есть файл; та же кнопка есть в «Правке». Экран стоит на
`PictureListActivity`, как «Пересечения». Касание говорит, из чего сложено число, по какому документу и что ещё лежит в этом месте; у
колонны и балки — что приходит и куда уходит. Полосы на струях бегут, пока в системе не выключены анимации. Таблица: колонны, сваи,
загружения с источниками (`.ods`, `.xlsx`). Программа слоя для OpenGL собирается при первом слое: обычный просмотр 3D её не трогает.

**API.** Операция `loads` и поле `loads` в `view` и `show` (`docs/API.md`, «Loads of a house»). `show` с `loads` открывает этот экран.

**Попутно.** Легенда шкалы в картинке `view` писала «?» вместо букв не из латиницы («т», «кН»). В таблицах появились числа с одним знаком
после запятой.

**Сверено с домами SIKKATU.**

| | `house-a` | `c02-c1` |
| --- | --- | --- |
| вес дома, т | 124,3 | 510,2 |
| загружения, т | 77,3 · 40,2 · 6,7 · 11 · 6,5 | 302,7 · 178,3 · 29,2 · 39,6 · 27,6 |
| самая нагруженная колонна | 3/Б, 143,2 кН = 14,6 т | 3/В, 365,8 кН = 37,3 т |
| самая занятая свая | 63,9 из 81,8 кН = 78 % | 127,4 из 145,6 кН = 88 % |
| сумма по сваям, кН | 1390,81 | 5664,7 |
| нагрузок, элементов | 220, 110 | 493, 248 |

Все числа совпали с таблицей, которую SIKKATU дал для проверки. Дома эти в репозиторий не положены; для тестов есть
`tests/fixtures/sikkatu-house-b.loads.json`: файл для дома, который здесь уже был, с нагрузками по простому правилу, без расчёта.

**Проверено.** Ядро: 687 тестов, 0 падений (было 674). JVM: 569 тестов, 0 падений (было 563). `cargo clippy … -D warnings`, сборка
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`,
`tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Экран просмотрен на обоих домах вместе с моделью: код OpenGL
приложения рисовал через программный OpenGL ES 3.2 (Mesa), ошибок GL нет, касание пола находит его нагрузку. Таблицы открыты в
LibreOffice (`.ods` и `.xlsx`).

**Не сделано.** Версия не поднята: номер, с которого есть нагрузки, назначается вместе с выпуском. APK здесь не собирался, на планшете не
открывалось, в Excel таблицы не открывались.

## 2026-12-24 — PDF в масштабе и замечания на чертежах

Патч 10 ТЗ 4. «Инструменты» → «PDF и печать» и «Замечания».

**PDF.** Пишет ядро, без библиотеки: `pdf/` — сам файл (1.7, PDF/A-2b, с приложенными записями PDF/A-3b), шрифты и чернила; `plot/` — что и в
каком масштабе ложится на страницу. Две операции: `plot` говорит, какие вышли бы страницы, `save_as_pdf` пишет их. Экран рисует рамку
бумаги по ответу `plot`, поэтому на бумаге то, что было в рамке.

- **Масштаб точный.** Место внизу страницы занимает линейка 100 мм (в дюймовом чертеже 4 дюйма): приложил линейку — видно, не сжал ли
  страницу принтер. Просмотрщику сказано не подгонять (`PrintScaling None`), Android — размер бумаги первой страницы.
- **Масштаб есть и в файле:** `/VP` и `/Measure` на модель и на каждый видовой экран. Программа, которая мерит в PDF, знает его без
  калибровки.
- **Без масштаба в запросе** берётся первый из ряда линейки (1:50, 1:75, 1:100 …, в футах 1/4" = 1'-0" …), в котором помещается всё.
- **Не помещается** — чертёж идёт на несколько страниц с нахлёстом 10 мм, линиями реза и схемой, как их склеить. Страниц, на которых пусто, нет.
- **Листы чертежа** печатаются по своим настройкам: бумага, поворот, окно, масштаб, стиль (`monochrome.ctb` — чёрным). Каждый видовой экран
  обрезан по своему краю, в том числе не прямоугольному, и повёрнут, как задано.
- **Цвета тёмного экрана на белой бумаге:** белое становится чёрным, светлое — темнее, пока его не видно на белом. Маска,
  которую сам человек закрасил белым, остаётся белой.
- Дуги остаются дугами, текст ищется и копируется на любом письме, слои чертежа выключаются в просмотрщике.

**Замечания.** Хранятся рядом с чертежом, в `ИМЯ.bcf` (BCF 2.1), сам чертёж не меняется. Точка, облако, стрелка, линия от руки;
фото с камеры и из галереи, на которых можно рисовать; голос; кому и к какому дню; ответы. Всё это стандартные части BCF 2.1, другие
программы их читают; голос — приложенный документ. Место записано в метрах, и у замечания оно не сдвинется, если единицы чертежа
исправят.

- **Чертёж из чужого приложения** (`content://`): положить рядом с ним нельзя, замечания лежат в папке приложения под его адресом.
- **Замечания к модели терялись:** 3D открывает копию файла из кэша, и `.bcf` ложился рядом с копией. Теперь сеанс знает, где лежит
  сам файл (`notes_at`).
- **Булавки в 3D.** Метка открытого замечания была крестиком в 12 см, на экране его не видно, и она пропадала при первом же касании. Теперь на
  элементе стоит такая же булавка с номером, как на чертеже, видна сквозь стены и крышу, касание открывает замечание.
- **Android убил приложение, пока снимала камера:** черновик, фото и запись лежат в папке приложения, замечание дописывается без
  открытого чертежа.
- **Из фото убраны** координаты съёмки: снимок уходит подрядчику.
- **Запись файла:** во временный рядом и переименование. Там фотографии за день, половина файла хуже, чем старый.
- Файл уходит вместе с чертежом: в архив, при распаковке, при удалении.

**Печать.** `PrintManager` требует настоящий `Activity`, а экраны приложения стоят за контекстом своего языка (`AppLanguageContext`), и система отвечала
«Can print only from an activity». Печатает отдельный прозрачный `PrintActivity`.

**Масштаб на экране.** В углу одна подпись вместо двух («1 м», «2 м»), и угла нет, пока на чертеже лежит бумага: тогда считается масштаб
бумаги.

**Измерено.** Линия в один метр при 1:50, чертежи в мм, см, м и дюймах: в двух чужих программах (Poppler, MuPDF, 1200 точек на дюйм)
20,00 мм по оси. 467 чертежей DXF и DWG: 457 открылись, 303 с содержимым модели, 20 с листами; 626 файлов PDF, `qpdf --check` без
замечаний, самый долгий 1,6 с (чертёж в 28 МБ), самый большой 2,9 МБ. veraPDF: все 626 — PDF/A-2b, файл с замечаниями и голосом — PDF/A-3b. Файлы замечаний проходят схемы
BCF 2.1 (`markup.xsd`, `visinfo.xsd`, `extensions.xsd`).

**Проверено.** Ядро: 728 тестов, 0 падений (было 687). JVM: 587 тестов, 0 падений (было 569). Мутации: 19 в ядре и 16 в приложении, поймана каждая. `cargo clippy … -D warnings`, то же с
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py`, `tools/check_licenses.py`,
`tools/sync_readme.py --check` чисты. Эмулятор Android 12, 1280 × 800 и 720 × 1560: рамка, страницы, печать до выбора принтера, лист с четырьмя видовыми
экранами, замечание с облаком, стрелкой, снимком камеры, рисунком на снимке, голосом и сроком, замечание к стене в 3D.

**Не сделано.** На настоящем принтере не печаталось. Подложка (фото, скан) в PDF не идёт: она не часть чертежа. На планшете не проверялось.

## 2026-12-24 — Экран не закрывается, когда человек уходит в другое приложение

Замечание владельца после проверки патча 10: экран замечания пропадает при переключении между приложениями.

- **Причина.** `MainActivity` была `singleTask`: значок приложения (и панель задач планшета) запускает её заново, и Android закрывает всё, что над ней.
  Для 3D это обходила `ViewerMemory`, у остальных экранов обхода не было. Через «Недавние» экран оставался. Повторено на эмуляторе.
- **Решение.** `MainActivity` теперь `singleTop`, значок возвращает тот экран, что был. Главный экран по-прежнему один (`MainScreens`): второй,
  который Android может запустить сверху, сразу закрывается. Файлы других приложений принимает невидимый `OpenActivity`: если главный
  экран запустили тем же самым файлом, Android сам файл второй раз не передаёт, а только показывает приложение. Выбор
  «всегда открывать в SikkatuCAD» после обновления система спросит ещё раз.
- **Недописанное замечание** лежит на диске с той минуты, как экран ушёл с глаз. Если приложение выгрузили, смахнули из списка или поверх
  открыли другой файл, главный экран предлагает дописать: текст, фото, запись и место на месте.
- **`show` агента** ждёт, пока на экране недописанное замечание или фото от него, как ждёт несохранённых правок.
- **Номер сеанса** из прошлого процесса больше не используется: в новом под тем же номером может быть другой чертёж.
- **Уведомление API** открывает свой экран над главным: «Назад» ведёт в приложение.

**Проверено.** JVM: 592 тестов, 0 падений. Мутации: 10, поймана каждая. Эмулятор Android 12: значок над замечанием, выгрузка (`am kill`) и значок, смахивание и значок,
файл из проводника над замечанием, второй файл, «Дописать», уведомление API и «Назад».

## 2026-12-24 — Результаты расчёта дома из SIKKATU

SIKKATU положит рядом с моделью третий файл: `model.results.json` (формат `sikkatu-model-results`, версия 1; пока черновик, закрепится в его
патче 4.6). Приложение находит его само и показывает четырьмя видами: запас, прогиб, эпюры, плиты.

**Ядро.** `results.rs` читает файл, `ifc_doc/ifc_results.rs` ставит его на модель. Общее с нагрузками вынесено, чтобы не было двух копий:
`beside.rs` — файл рядом с моделью, загружения, сочетания, поля запроса; `ifc_doc/ifc_house.rs` — дом, этажи, числа словами. Рисунок лёг в
тот же слой `layer.rs`; ему добавлены грани с цветом в каждом углу, карта без света (её цвет сверяют со шкалой) и примечания под легендой.

- **Чего числа не говорят, видно всегда.** Примечания файла стоят на экране над видами, в ответе API и на самой картинке `view`. Части без
  проверок бледные, и сказано, сколько их: «не проверялось» — не «хорошо».
- **Силы сразу в худшем случае.** `most` и `least` берутся из файла: суммой загружений их не получить. Сочетание или одно загружение
  выбирается отдельно для прогиба и для сил.
- **Подписи прогиба честные.** Прогиб между опорами известен только для сочетания, по которому его считают нормы (на прогибы, длительное, самое
  тяжёлое). Под другим сочетанием на подписях, на сколько опустится плита вместе с домом, и экран об этом говорит.
- **Шкала одна на весь дом,** какой бы этаж ни был выбран: цвета и высоты эпюр этажей можно сравнивать.
- **Касание эпюры или плиты** говорит числа этого места, а под ними по всей длине или по всей плите.
- Проверки и силы, которых программа ещё не знает, показываются под словом из `names` файла: прочность и трещины появятся сами.

**Нагрузки.** Из файла читаются новые поля: названия сочетаний, этаж нагрузки (старый файл по-прежнему разбирается по высоте), оси у всех частей.
Сваи называются по номеру и месту: «Свая 17 (3/В)».

**Приложение.** `HouseFileActivity` — общий экран файлов рядом с моделью, на нём стоят «Нагрузки» и «Расчёт»; из одного можно перейти в
другой. На телефоне, который держат стоя, внизу 3D остаётся одна кнопка из двух, иначе слова на панели обрезаются. Таблица: проверки, силы, плиты,
сваи (`.ods`, `.xlsx`), в килоньютонах.

**API.** Операция `results` и поле `results` в `view` и `show` (`docs/API.md`, «Results of a calculation»).

**Сверено с домами SIKKATU** (те же, в репозиторий не положены).

| | `house-a` | `c02-c1` |
| --- | --- | --- |
| балок и колонн, плит, свай, частей | 63 · 6 · 29 · 110 | 153 · 13 · 57 · 248 |
| проверок; частей без проверок | 69; 41 | 149; 99 |
| самая занятая свая | 78 % | 87 % |
| самый большой прогиб к пределу | 9 % | 35 % |
| наибольший изгиб балки, кН·м | 17,5 | 89,39 |
| наибольшее сжатие колонны, кН | 180,25 | 432,38 |
| ниже всего под `cmb-13`, мм | 10,28 | 23,46 |

Числа совпали с таблицей SIKKATU. Ещё 770 чисел (наибольшие по каждому виду, силе и сочетанию, силы отдельных частей) пересчитаны из файлов
отдельным скриптом: расхождений больше округления нет. Сваи здесь и на экране нагрузок отличаются (87 и 88 %). Оба числа
считает SIKKATU: для нагрузок делит вес по рычагам, для результатов считает весь каркас по жёсткости. Сумма по сваям одна, 5664,7 кН;
карточка сваи это объясняет.

В репозитории для тестов `tests/fixtures/sikkatu-house-b.results.json`: числа по простому правилу, не расчёт.

**Проверено.** Ядро: 743 теста, 0 падений (было 728). JVM: 598 тестов, 0 падений (было 592). `cargo clippy … -D warnings`, сборка
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`,
`tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Экран просмотрен на обоих домах вместе с моделью через программный OpenGL
ES 3.2 (Mesa), ошибок GL нет, касание карты плиты находит её клетку. Таблица открыта в LibreOffice (`.ods` и `.xlsx`).

**Не сделано.** Версия не поднята. APK здесь не собирался, на планшете не открывалось, в Excel таблицы не открывались. Если SIKKATU поправит
формат, пока он черновик, чтение поправится вслед.

## 2026-12-24 — Результаты расчёта: числа у края опоры и готовые выводы

SIKKATU закрепил формат `sikkatu-model-results` 1 и добавил четыре необязательных поля. Прежние поля и смысл не изменились: программа до этого
патча читает новые файлы как есть.

- **`free_mm` и `over`: что внутри опоры, не считается.** В расчёте опора — точка, поэтому на оси колонны и над сваей число тем больше, чем мельче
  сетка. Нормы берут силу у края опоры. Куски эпюр внутри опор бледные, клетки плит над опорами серые, и в шкалу они не входят. Касание
  такого места говорит, что число здесь ничего не значит.
- **`peaks`: подписи берутся отсюда.** Наибольшее число каждой силы, его место и сочетание. Карточка и таблица называют это сочетание.
- **`summary`: что показал расчёт.** Готовые предложения стоят в виде «Запас» и в ответе `results`. Предложение о детали ведёт к ней, неладное
  отмечено знаком и стоит первым.
- **Ступень на краю опоры.** Место, где сила меняется скачком, записано дважды, и число до скачка принадлежит опоре. Отрезок нулевой длины
  между ними свободным не считается: в образце SIKKATU такое число попадало в шкалу (`house-a`, изгиб колонн: 10,51 вместо 9,85 кН·м).
- Файл без этих полей показывается целиком, как раньше.

| Наибольшее в худшем случае, `c02-c1` | было | стало |
| --- | --- | --- |
| изгиб балок, кН·м | 89,39 на оси колонны | 73,31 у её края |
| момент плит вдоль X, верх растянут, кН·м/м | 15,31 в середине клетки | 18,13 у края опоры |

**Сверено.** Оба дома из нового архива: 2190 чисел (наибольшее по каждому виду и силе и каждая подпись) пересчитаны из файлов отдельным
скриптом, расхождений больше округления нет. `peaks` всех 722 сил равны наибольшим числам между гранями.

**Проверено.** Ядро: 745 тестов, 0 падений (было 743). JVM: 598 тестов, 0 падений (новое проверяют прежние тесты экрана, они дополнены).
`cargo clippy … -D warnings`, сборка `--no-default-features`, `cargo check --target aarch64-linux-android`,
`tools/check_fdroid_metadata.py --release`, `tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Экран просмотрен на `c02-c1` с
моделью через программный OpenGL ES (Mesa).

**Не сделано.** Версия не поднята. APK здесь не собирался, на планшете не открывалось.

## 2026-12-24 — Нагрузки и расчёт: поля следующего патча SIKKATU

SIKKATU в патче 4.8 добавит необязательные поля и прислал пример `manifest.json`. Чтение готово заранее, файлы до 4.8 показываются как прежде.

- **Одно число у сваи на двух экранах.** Если дом рассчитан, сваи в файле нагрузок берутся из расчёта (`run`), а допустимое делится на
  наихудшую нагрузку `most_kn`, а не на сумму загружений. Если часть загружений выключена, процент снова считается по сумме: наихудшего для
  части никто не знает. Экран говорит, что сваи из расчёта, а остальное по рычагам. Объяснение разницы в карточке сваи остаётся только для
  файлов без `run`.
- **Сочетание у прогиба.** Раньше экран писал, что нормы считают прогиб по самому тяжёлому из длительных сочетаний. Это неверно: хуже всего
  каждой балке своё. В двух домах SIKKATU, если взять перемещения из файла, самое тяжёлое (`cmb-13`) худшее у 27 балок из 114, хотя сами
  прогибы отличаются не больше чем на 0,07 мм.
  Теперь оно названо только тем, под чем нарисован дом, на подписях наибольший прогиб, а сочетание прогиба пишется, когда оно есть в файле
  (`combination` у проверки).
- **Почему нет результатов.** Причина берётся из `left_out` в `manifest.json` словами SIKKATU: дом изменился после расчёта, силы не сошлись.
  Кнопка «Расчёт» тогда стоит, и её экран это говорит. Дом, который не считали, кнопки не имеет, причину говорит инструмент в «Правке».
- **Новый вид нагрузок** (бак, рояль) читается и называется словом файла; на это добавлен тест.
- `sags_by` в ответе `results` переименовано в `shape_by`. В выпусках этого поля ещё не было.

**Сверено.** Файлов 4.8 ещё нет, они собраны из присланных домов: у свай нагрузок взяты реакции и наихудшая нагрузка из результатов. У всех 29 и
57 свай процент на двух экранах совпал (наибольшие 78 и 87 %), сумма по сваям та же.

**Проверено.** Ядро: 749 тестов, 0 падений (было 745). JVM: 600 тестов, 0 падений (было 598). `cargo clippy … -D warnings`, сборка
`--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`,
`tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Экраны просмотрены через программный OpenGL ES (Mesa).

**Не сделано.** Версия не поднята. APK здесь не собирался, на планшете не открывалось. Настоящие файлы патча 4.8 не проверялись.

## 2026-12-24 — Замечания в 3D: второе, третье и после удаления

Замечание владельца после патча 10: в модели получилось поставить одно замечание, второе не добавить, кнопка молчит; после удаления то же, а
поверхность остаётся красной.

- **Причина.** Кнопка «Замечание» была только у выбранного элемента. Когда выбора нет, остаётся «Замечания»: пустой список она
  показывала строкой «Замечаний пока нет», а строка стояла под боковой панелью, и её не было видно. В непустом списке кнопки «новое» не
  было. Красным был выбранный элемент (или подсветка из списка): он оставался выбранным и после того, как замечание записано или удалено.
  Повторено на эмуляторе.
- **Список как у чертежа.** «Замечания» в 3D открывает такую же панель сбоку (`NoteList`, один код на оба экрана): номер, текст, кто и к какому дню,
  отбор сделанных, «Новое замечание». Без выбора программа просит коснуться элемента; промах мимо дома просьбу не снимает, метка на пути касания не
  мешает. «Отмена», «Назад» и любой другой инструмент её снимают.
- **Строка списка** выбирает элемент и показывает его, если он был скрыт или за краем экрана. Остальной дом больше не бледнеет. На телефоне
  панель при этом уходит: рядом с ней модели не видно.
- **Красного не остаётся.** Когда человек возвращается с экрана замечания и оно записано, сделано или удалено, выбор снимается. Где замечание, показывает метка
  с номером.
- **Сообщения программы** видны и при открытой панели: рядом с ней, а на узком экране поверх неё, на шесть секунд. Касание их убирает. Это
  относится ко всем сообщениям 3D-экрана.

**Проверено.** JVM: 602 теста, 0 падений (было 600), в том числе без системных шрифтов. Мутации: 15, поймана каждая. Эмулятор Android 12, 1280 × 800 и
720 × 1560: пустой список, первое и второе замечание, касание строки, удаление обоих, снова пустой список.

**Не сделано.** На планшете не проверялось. Эмулятор смотрел сборку до PR #70, #71 и #72; тесты прогнаны уже вместе с ними.

## 2026-12-24 — Выпуск 1.5.0: README с показом, руководство для новичков, тяжёлые вещи под пальцем

**README.** На каждом из четырёх языков теперь показ: анимация на 27 секунд и десять роликов по 11–19 секунд с экранов приложения на том же языке.
Списки функций прежние, они свёрнуты под своими заголовками. `tools/sync_readme.py` в README приложения показ не берёт: пропускает строки HTML, строки из
одних ссылок и раздел с роликами.

- Формат — анимированный AVIF: GitHub показывает его в README прямо из репозитория, проигрыватель и чужой хостинг не нужны. Все 44 ролика и четыре
  картинки руководства — 11,9 МБ, около 3 МБ на язык; самый большой файл 855 КБ.
- 15 кадров в секунду, `libsvtav1`, `preset 4`, `crf 50`, 10 бит, `scm=1` (содержимое экрана): мелкие подписи остаются чёткими.
- Снимки для страницы магазина (`fastlane`) были с одной из первых версий и только английские. Теперь их по пять на каждом языке.

**Руководство для новичков.** 42 страницы A4 на каждом языке: картинка экрана, на ней номера, рядом шаги. PDF весят 5,2–5,6 МБ, в репозитории их нет:
они лежат рядом с APK выпуска, README ведёт туда (`releases/download/v1.5.0/…`).

**`docs/guide`: всё, из чего это сделано.** Чтобы новая функция получила страницу и ролик, не нужно начинать с нуля.

- `texts.toml` — тексты, четыре языка друг под другом. Название кнопки пишется ключом строки (`[[tool_trim]]`) и берётся из приложения: переименованная
  кнопка переименуется и в руководстве.
- `pictures/` — 208 снимков экрана (7,7 МБ, AVIF 4:4:4) и места номеров на них.
- `build.py` собирает PDF, `--check` проверяет, что на месте каждый текст, кнопка, картинка и номер. То же делает новое действие GitHub `Guide`: по
  кнопке, после правок в папке и на теге версии.
- `studio/` снимает экраны заново без планшета и эмулятора: настоящие экраны приложения идут на компьютере, как в `ScreenTest`, рисует их графика Android
  (`GraphicsMode.NATIVE`), а 3D рисует Mesa. Сценарии — `scenes/Clips.kt` и `scenes/Guide.kt`. В CI это не собирается. Дом, на котором всё снято, в
  репозиторий не положен.

**Приложение.** Нашлось при съёмке на настоящих файлах SIKKATU 4.8:

- **Касание бака, рояля, стены, лестницы на экране «Нагрузки»** говорило, что про эту деталь в файле ничего нет. Файл о них знает: они лежат на
  каркасе. Теперь карточка говорит, сколько это весит, из чего сложено и кто принимает; бак назван словом файла, а не `thg-1`. В API у `loads` с `of` это
  поля `gives`, `says`, `values`.
- Значки нижних панелей и шапки 3D — в одном стиле с остальными, а не системные Android; карточка поверх чертежа и модели скруглена со всех сторон.

**Сверено** с файлами SIKKATU 4.8 (два дома): у всех 29 и 58 свай доля на экранах «Нагрузки» и «Расчёт» одна, суммы по сваям 1390,8 и 5680,3 кН.

**Проверено.** Ядро: 751 тест, 0 падений (было 749). JVM: 603 теста, 0 падений (было 602), в том числе без системных шрифтов.
`cargo clippy … -D warnings`, сборка `--no-default-features`, `cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`,
`tools/check_licenses.py` и `tools/sync_readme.py --check` чисты. Все четыре PDF просмотрены по страницам, `qpdf --check` без замечаний; сборка по шагам
действия `Guide` (чистое окружение Python 3.12) даёт те же файлы. Студия поставлена с нуля в пустую папку и сняла заново страницы руководства и ролики.

**Замечено, не исправлено.** Инструмент трассы спрашивает направление отвода у ядра на потоке экрана (`Viewer3dActivity.snapRun` → `run_directions`).
Вопрос не касается документа, ждать там некого, но `ScreenTest` такое не пропускает: тест, который ведёт трассу пальцем, на этом упадёт.

**Не сделано.** APK здесь не собирался, на планшете не проверялось. Действие `Guide` на GitHub ещё не запускалось: его шаги выполнены на такой же системе
(Ubuntu 24.04, Python 3.12). Снимки сделаны на компьютере, а не на планшете: экраны те же, но без строки состояния Android.

## 2026-12-25 — PDF и чужие чертежи, снег, сети, арабские числа

Одним патчем: файлы SIKKATU версии 2, проверка приложения по двум спискам замечаний, числа рядом с арабскими словами. Каждое замечание сначала повторено
на нашем коде, подтвердились все.

### Снег лежит по-разному (файлы SIKKATU версии 2)

У случая загружения появилось поле `instead_of`: мешок снега на одном скате стоит вместо ровного снега. Вместе они не складываются: сумма «всё сразу» берёт
один из них, множители, которые включают два, ядро не принимает (`loads_cases_apart`, `results_cases_apart`), а на экране выбор одного выключает другой.
Файлы версии 1 читаются как раньше. По образцам дом b09 весит 227,1 т, b11 — 151,6 т (SIKKATU называет для него 151,7).

### PDF чертежа становится чертежом (`src/pdf_read.rs`)

Страницу читает `hayro-interpret` 0.10.0, из того, что она рисует, получаются отрезки, полилинии, дуги, заливки и тексты.

- Дуга окружности в PDF — это кривые Безье. Куски, которые лежат на одной окружности с точностью 0,002 мм бумаги, снова становятся дугой или кругом.
- Слои — из самого PDF. Если их нет, линии делятся по толщине и цвету пера: стены от размеров на бумаге отличает именно это.
- Белая заливка — маска (`WIPEOUT`): под ней ничего не видно, как на странице.
- Масштаб берётся из надписи («1:100», «М 1:50»), вписывается или считается по двум точкам.

Сверка: чертёж `SONSBEEK-V1`, лист A0 в 1:50, напечатан и прочитан обратно. Вернулись 6636 отрезков из 6636, 40 дуг, 32 круга, 22 заливки, 74 текста из 74.
Наибольшая ошибка 0,021 мм в размерах здания.

### Стены и комнаты с чужого чертежа (`src/find_walls.rs`)

Пары параллельных линий на расстоянии стены (до 800 мм) сводятся в стены, стены продлеваются до пересечений, разрывы между ними — двери и окна: дверь видна по
дуге, окно по линиям стекла, без того и другого находка помечена как сомнительная. Комнаты — то, что замкнуто осями стен. Слой берётся по имени, а без него
тот, чьи линии замыкают больше всего площади.

| План | Найдено | Сверка |
|---|---|---|
| FZK-Haus: DXF, его PDF и PDF без слоёв | 9 стен, 5 дверей, 9 окон, 4 комнаты, все три раза | площади 53,83, 22,07, 12,50, 12,99 м²; в модели 53,83 (три помещения без стен между ними), 22,07, 12,50, 12,98 |
| Duplex, этаж 1 | 13 стен, 6 дверей, 4 окна, 4 комнаты | |
| Клиника, этаж | 536 стен, 183 комнаты | 0,15 с |

### План этажа листом (`src/ifc_doc/ifc_plan.rs`, `src/plan_sheet.rs`)

Срез модели на 1,2 м, оси, размеры в три ряда, марки проёмов, площади, таблица. Ни одна надпись не ложится на другую: это проверяет тест. FZK-Haus — 0,3–0,5 с,
Duplex — 0,6 с, клиника — 4,1 с на все этажи.

### Чертёж показан верно

- **3DSOLID** (`src/acis/`). Разбивка тел на треугольники взята из `acadrust` 0.6.9 (`render/tess.rs`): включить её там можно только вместе с `wgpu`. Два файла
  остаются под MPL-2.0, об этом сказано в `NOTICE.md`. Изменено: допуск в четыре раза мельче, грани больше чем с 64 контурами и контуры больше чем с 256 рёбрами
  не отбрасываются, вершина конуса — целый контур. Тело показано целиком или никак: иначе рисуются линии, которые хранит файл, а если их нет, оно посчитано
  в «Не показано». Цилиндр, конус, шар, тор и куб: объём не меньше 98 % точного.
- **`src/scene_more.rs`, `src/around.rs`**: порядок `SORTENTS`, `WIPEOUT`, `XLINE`, `RAY`, `IMAGE`, `UNDERLAY` (PDF), `XREF`, `OLE2FRAME` (рамка и имя программы);
  `src/tolerance_build.rs`: рамки допусков. Файл ищется рядом с чертежом: по концу пути, который в нём записан, потом по имени в папках ниже, на три вглубь.
- `acadrust` при записи DXF заново нумерует только те объекты, которые есть в таблице порядка, и порядок рассыпается. Поэтому при сохранении таблица
  дописывается до полной (`cad_write.rs`, `whole_orders`).
- Образец `mep_sonsbeek_bg_water_gas_cv.json` обновлён: два вставленных документа (`OLE2FRAME`) теперь видны рамкой и именем, это 4 новых примитива.

### Модель

- **Арматура.** Стержень, записанный частью плиты или стены, пропадал из ведомости: ядро считало его слоем стены. Теперь у арматуры свой вид `rebar`: класс, диаметр,
  длина, масса, кг на м³ бетона. Диаметр и длина берутся из типа, стержня, его величин или геометрии. Один `IfcReinforcingBar` с несколькими телами — столько же
  стержней.
- **`validate`** смотрит и правила геометрии (`ifc::geometry::rules`). Правка отклоняется только за ту ошибку, которую принесла она сама.
- **Оси** (`IfcGrid`) — на виде сверху и на срезе, замер к ним притягивается. **Часы солнца** (`sun`): положение солнца по уравнениям калькулятора NOAA, каждые две
  минуты, от середины окна. **`.ifczip`** открывается без распаковки (в записи от 2026-12-02 было иначе). **BCF 3.0** читается, `notes_copy` пишет 2.1 или 3.0.

### Сети

- **Прибор больше не уводит стояк** (`ifc_follow.rs`). Его ветка перекладывается от порта до ближайшего, что стоит на месте, с прежним размером и уклоном.
- **Трасса сама обходит препятствия** (`ifc_route.rs`). Поиск по сетке из граней препятствий, до трёх путей. Место под отвод и прямой кусок между отводами —
  условие, а не штраф. Слив вверх не идёт. По 50 случайных трасс воды в трёх домах: путь нашёлся в 44, 40 и 43, пересечений 0, в среднем 0,65–1,08 с;
  сливов найдено 23 из 23, пересечений 0. Не нашёлся — сказано, что мешает.
- **Правила** (`ifc_mep_rules.rs`) берут числа из `palette.json`: раньше их никто не читал. Там же новые: наименьший уклон, радиус и прямой кусок.
- **Гильза в плите** — на 30 мм выше чистого пола (СП 73.13330.2016, п. 6.1.14), а не на 20 мм над плитой; есть и стальная.
- **При пересечении уступает тот, кто может**: самотёчная труба никому, дальше воздуховод, напорная труба, лоток.

### Приложение

- «Открыть» PDF: «Как чертёж» или «Под эскиз»; страница, масштаб, а если он не написан — по известной длине пальцем (`PdfDrawing.kt`).
- «Инструменты» → «Найти стены и комнаты» (`WallsTool.kt`, `FoundWalls.kt`).
- 3D: «План этажа (DXF)», «Часы солнца», «Проверить сети» списком по видам с подсветкой, «Найти путь» в карточке трассы (`ModelQuestions.kt`, `ModelLists.kt`).
- На листе видны маски и картинки (`SheetImages.kt`). Число примитивов сцены и объектов экрана одно и то же: по нему считает `parts`.

### Числа рядом с арабскими словами

**Ошибка.** Для показа программы снимался план с арабскими подписями. На экране площадь гостиной «94.4 م²», а на листе PDF — «4.49 م²». Ядро клало всю
строку справа налево, как только первая буква в ней арабская или еврейская, и цифры разворачивались вместе со словами. Так же было в трёхмерном виде чертежа
и на снимках для ИИ-агента: их рисует тот же `font.rs`. Экран чертежа рисует Android, там числа верные, поэтому ошибку легко не заметить: проверил на экране,
распечатал другое.

На листе с планом первого этажа перевёрнуты были все десять площадей из десяти: 6.4 → 4.6, 58.7 → 7.85, 59.4 → 4.95, 27.5 → 5.72 и так далее. В тексте, который
копируется из такого PDF, стояло то же самое (poppler, PDFium).

**Исправление.** Строка делится на части, которые идут в одну сторону, по правилам Unicode (UAX #9, пакет `unicode-bidi`, MIT или Apache-2.0). Числа и
латинские слова среди арабских стоят слева направо, арабское слово в латинской строке — справа налево, скобка открывается в нужную сторону. Строки без таких
букв выкладываются как раньше.

**Осталось.** Строка длинного арабского текста, которая после переноса начинается с латинского слова, выкладывается как латинская: порядок слов в
ней обратный, числа верные.

### Проверено

Ядро: 812 тестов, 0 падений (было 751). JVM: 622 теста, 0 падений (было 603). `cargo clippy … -D warnings`, сборка `--no-default-features`,
`cargo check --target aarch64-linux-android`, `tools/check_fdroid_metadata.py --release`, `tools/check_licenses.py` (192 пакета) и `tools/sync_readme.py --check`
чисты. Проверка из `cadtool.yml` на `example_2018.dwg` и FZK-Haus пройдена здесь. Экраны сняты студией из `docs/guide` и просмотрены.

Библиотека ядра стала больше из-за чтения PDF: для x86-64 в сборке `release` с 26,5 до 36,5 МБ, в сжатом виде с 10,6 до 14,7 МБ.

Изменённые тесты и почему: `DrawingShownScreenTest` проверял «Не показано» на рамке допуска, она теперь рисуется, вместо неё взят `SHAPE`;
`SceneLoaderFillTest`: заливка без контура остаётся пустым объектом, а не пропадает, иначе сбивается счёт `parts`; в `dxf_open.rs` у файлов с телами и маской
больше примитивов.

**Не сделано.** APK здесь не собирался, на планшете не проверялось. Картинка, PDF и другой чертёж находятся, только когда лежат рядом с открытым файлом: файл,
который открыли из «Загрузок», приложение копирует к себе один, без соседей. `SHAPE` и содержимое `OLE2FRAME` не рисуются. Тексты, напечатанные в PDF кривыми,
остаются кривыми. План этажа другого дома по картинке (скан) стены не даёт: нужны линии.

## 2026-12-25 — Арматура не теряется при копировании, версия в настройках, BCF 3.0 с кнопкой (ЖБ-0)

### Арматура

- **Копия элемента берёт его части** (`copy_whole` в `ifc_author.rs`): стержни, каркасы, стержни в каркасах, слои, марши. `CopyProduct` из `openbim-ifc` копирует один
  элемент с тем, что заполняет его проёмы, частей он не трогает. Поэтому копия плиты приходила без арматуры, а копия этажа — без стержней, записанных частями:
  в образце `rebar.ifc` терялись 44 из 103. Каждая часть ставится относительно копии своего целого, все части одного целого связывает одно `IfcRelAggregates`.
- Часть, которая ещё и сама записана на этаж, при копии этажа берётся один раз, вместе со своим целым.
- Набор `SKT_Element` снимается со всех копий, и с частей тоже.
- **Карточка стержня** (`quick_report`, `kind: "rebar"`): диаметр, сталь, длина, сколько стержней, масса, в чём лежит. Раньше там стояло имя плиты вместо
  этажа, вид `other` и объём 0.
- **Этаж части — этаж целого** (`storey_of` в `ifc_doc.rs`): `summary`, `get` и `mesh_report` больше не называют стержни внутри бетона стоящими вне этажей.
- Сетка из Revit, у которой стороны записаны в футах, взвешивается по нарисованным стержням. У стержня со скруглёнными углами скругления вычитаются из длины.
  `takeoff` с одной арматурой знает объём стен.

**Замер.** Пробный дом SIKKATU, 5227 стержней (`house-full-swept.ifc`), два ядра x86-64, вместе с открытием файла и проверкой до и после: копия плиты с 448
стержнями 1,3 с, копия этажа, 2158 элементов, 4,8 с.

### План этажа (DXF)

- Слои, стиль размеров `SKT_DIM`, стиль текста `SKT`, штрихпунктир осей `SKT_DASHDOT` и версия AC1027 — как на листах SIKKATU (`spikes/dxf` в её репозитории). Цвета
  и толщины линий прежние.
- Размеры с засечками, а не со стрелками: так на строительных чертежах (ГОСТ Р 21.101, размерные линии). В пробе SIKKATU у `SKT_DIM` стрелки.
- Заливка каждой стены и колонны, двери, окна, то, что видно ниже сечения, и надписи помещения несут `guid:<GlobalId>`. Общий контур разрезанных стен ничей.
- Текст внутри блока размера берёт стиль текста из стиля размера (`letters_of` в `dim_build.rs`), раньше всегда был `Standard`.
- Стрелка севера стоит правее названия. На FZK-Haus с длинным названием она ложилась на его буквы.

### Приложение

- **BCF**: «Отправить замечания» спрашивает версию, 2.1 или 3.0, и что сделать, отправить или сохранить (`NotesOut.kt`). Последний выбор запоминается. Такая же кнопка
  у замечаний на модель: раньше там её не было вовсе.
- **Какая это сборка** (`AppBuild.kt`): последняя строка настроек чертежа и модели, касание копирует её. Gradle берёт ответы `git describe` и дату коммита, без git или
  без истории строка говорит «сборка неизвестна». Ту же строку отдают `health` и `app.build` паспорта правок.
- **CI собирает APK и на теге.** До сих пор файл выпуска брали из сборки, которая прошла раньше тега: такой APK назвал бы себя прошлым выпуском. `.github/apk-build.sh`
  сверяет строку внутри APK с git, а на теге — с самим тегом, и даёт имя файлу.

### Проверено

Ядро: 822 теста, 0 падений (было 812). JVM: 625 тестов, 0 падений (было 622). Всё на свежем клоне, вместе с `cargo clippy … -D warnings`, сборкой
`--no-default-features`, `cargo check --target aarch64-linux-android` с примером `ifc_probe`, `tools/check_licenses.py`, `tools/check_fdroid_metadata.py --release` и
`tools/sync_readme.py --check`. `.github/apk-build.sh` проверен на файле ресурсов, который собран из этих же исходников: строка совпала с git, чужой тег он не принял.

Изменённые тесты и почему: `plan_sheet.rs` ищет слои под новыми именами; `NoteScreenTest` после «Отправить замечания» выбирает версию BCF; `passport.rs` ждёт поле
`build` в `app`.

**Не сделано.** APK здесь не собирался, на планшете не проверялось. Файлы плана не открывались в AutoCAD и nanoCAD.

## 2026-12-25 — Арматура видна сквозь бетон: тело стержня, позиции, карточка (ЖБ-1)

### Сверено

Как показывают арматуру другие. Проверено по страницам, которые названы ниже, 2026-12-25; сами программы здесь не запускались. «Не описано» — на этих страницах.

| | SikkatuCAD | Trimble Connect | Autodesk Construction Cloud, телефон и планшет |
|---|---|---|---|
| Цвет по диаметру, позиции, стали | кнопка, всем | отдельное дополнение Rebar Labels: подписка на проект, плата за настройку, имена свойств задаёт администратор | не описано |
| Бледный бетон вокруг | той же кнопкой | «призрачные» объекты есть, для дополнения включаются отдельно | не описано |
| Стержень → вся позиция → вся арматура плиты | касаниями | в дополнении: список слева, несколько групп выбираются с клавишей Ctrl | не описано |
| Большие модели | 52 270 стержней: тела за 0,9 с на x86-64 | в справке: виды с более чем 2500 объектами рисуются медленнее | в справке: большие сложные модели могут уронить приложение |

Источники: nordics.construsoft.com/blog/rebar-labels-extension-for-trimble-connect; help.trimble.com, Connect for Mobile, Known issues and limitations;
help.autodesk.com, Viewer on Mobile FAQ. У Dalux страниц о показе арматуры не нашлось, поэтому его в таблице нет.

### Тело стержня

- `ifc_bar.rs` строит стержень сам: ось и радиус, труба из колец. Поддержаны `IfcSweptDiskSolid`, `IfcSweptDiskSolidPolygonal` со скруглением, выдавленный круг и
  `IfcMappedItem` на них. `StartParam` и `EndParam` не читаются: Allplan и другие пишут там числа, по которым стержень кончается на первом отрезке, а целая ось — это и
  есть стержень. Скругление, которое не помещается, рисуется острым углом, и стержень помечен `sharp`.
- Остальное (сетки телом BREP, стаканы, резьба) строит библиотека, как раньше.
- Больше 20 000 стержней в модели — труба из четырёх граней вместо шести, шаг дуги 45°.
- В `mesh` (SKMB) у стержня число граней трубы лежит в битах 8–15 флагов: по нему приложение знает середину трубы.

### Позиции

- `ifc_position.rs`: стержни с одинаковыми диаметром, сталью и формой до миллиметра — одна позиция. Номер берётся из файла (`SKT_Rebar.Position`, либо номер типа), иначе
  даётся следующий свободный. Стержень, прочитанный с другого конца, тот же самый.
- Длина резки — по оси с дугами (СП 63.13330, п. 10.3.33: у профиля оправка 5d, с Ø20 — 8d; у гладкой 2,5d и 4d). Ø20 4000 + 400 → 4341 мм.
- Операция `rebar`: позиции, сколько чего в какой плите; с `guid` — одна карточка с эскизом.
- `color_by`: `rebar:diameter`, `rebar:position`, `rebar:steel`, `rebar:face` (низ, верх, хомуты, стоячие, лежачие). Всё, что не стержень, при этом бледное. То же
  умеет `view`.

### Экран

- Вершина модели — 24 байта вместо 20: добавлены направление от оси и радиус. Шейдер не даёт стержню стать тоньше полутора пикселей, поэтому издалека это ровная линия,
  а не цепочка точек, а вблизи труба с тенью. В разрезе торец закрашен.
- Стержни рисуются с четырьмя отсчётами на пиксель в стороне от экрана (`SmoothTarget.kt`) и только когда они в цветах. Устройство, которое этого не может, рисует по-старому.
- `raster` ядра: стержень тоньше 1,3 пикселя — линия.

### Сравнение

`compare` сводит стержни к строкам по тому, в чём они лежат: диаметр, было, стало, сколько сдвинуто или изменено; сами `GlobalId` — в `bars`.

### Проверено

Публичные файлы (48 штук из `IfcOpenShell/files`): нарисованы все элементы арматуры, раньше не хватало 17. Пробный дом SIKKATU, 5227 стержней, два ядра x86-64:
тела за 0,13 с (своё тело у каждого) и 0,21 с (общее тело), раньше 0,7; `rebar` 0,43 с вместе с открытием. Тот же дом, где стержней стало 52 270: открытие 0,4 с, тела 0,9 с,
`rebar` 1,4 с.

Экран посмотрен на настоящем OpenGL ES 3 (Mesa, программный): цвета, карточка, позиция, вся колонна, разрез поперёк дома, вид вблизи. Шейдеры собираются, отсчёты
сводятся.

Ядро: 831 тест, 0 падений (было 822). JVM: 631 тест (было 625). Новые: `ifc_bar` и `ifc_position` внутри модулей, `tests/ifc_rebar.rs`, `tests/compare.rs`,
`BarsScreenTest`, `MeshModelTest`, `LookTest`. `ModelQuestionsScreenTest` читал чертёж плана, пока тот ещё писался, и изредка падал: теперь он ждёт целого файла.

Ядро в выпуске, x86-64: 36,77 МБ вместо 36,56, в gzip 14,74 вместо 14,67.

**Не сделано.** APK не собирался, кадры в секунду на планшете не мерились: ни с 5227 стержнями, ни с 50 000. Для этого есть «Тест FPS».

## 2026-12-25 — Проверка арматуры и пересечения стержней (ЖБ-2)

### Сверено

Что сказано в справке других программ (сами программы здесь не запускались, на тех же файлах не сравнивались):

- **Tekla Structures** (2022, 2025). Просвет между стержнями задаёт человек, отрицательный разрешает нахлёст, например чтобы не считать рёбра. Родные детали, которые входят друг в
  друга меньше чем на 0,25 мм, не показываются. Защитный слой меряется до граней своей детали, от торца стержня не меряется; стержень, который проходит сквозь грань детали, —
  находка, даже если он весь внутри захватки. У нас грань, к которой прилегает соседний бетон, гранью не считается.
- **Solibri.** Есть общее правило расстояния между элементами. На форуме просят правило для шага стержней, и советуют это общее.

Про пункты норм (шаг, просвет, нахлёст, анкеровка, доля стали), про одну находку на узел и про сдвиг, который её убирает, на просмотренных страницах ничего нет.
Revit, Allplan и Navisworks не проверялись.

Источники: support.tekla.com, «Settings in the Options dialog» и «Find clashes in a model» (2025, 2022); help.solibri.com, правило SOL/222; society.solibri.com, «Rules for
checking spaces of reinforcing bars».

Числа норм — те, по которым считает SIKKATU: `assets/norms/sp-ru` (файлы `details.json` и `materials.json` её репозитория, коммит и хеш проверяет тест в
`ifc_norm.rs`). Число 1,08 — как у неё в проверке узлов, код свой. Допуски укладки (СП 70.13330, ACI 117, EN 13670) из результата не вычитаются: модель — это
проект, а допуск относится к стройке.

### Как устроено

- `ifc_bar_lie.rs`: оси стержней в мире, бетон, решётка с ячейкой 0,5 м, которая находит близкие стержни, расстояния между отрезками, расстояние до треугольника.
- `ifc_bar_check.rs`: 16 проверок. Имена `joint … position` — как у SIKKATU, свои — `long`, `bend`, `lap`, `opening`, `loose`.
- `ifc_norm.rs`: числа и пункты. Страны в модели нет, поэтому без `norm: "sp63"` проверяется только геометрия, и ответ об этом говорит (`note`, `skipped`).
- Все стержни двух элементов — одна находка: сколько мест, худшее из них, `move` — наименьший сдвиг с шагом 5 мм до 60 мм, после которого стержни никому не мешают
  и бетона над ними не меньше прежнего.
- Чтобы не было ложных находок: два стержня на одной линии с нахлёстом — стык, а не столкновение; шаг в сетке сравнивается с обычным шагом этой сетки, и промежуток
  между надопорными стержнями двух опор дырой не считается; промежуток над проёмом тоже; хомутов внутри колонны у балки не ждут; стержень, который выходит из бетона
  на десять диаметров и больше, — выпуск; грань бетона, к которой прилегает другой бетон, защитного слоя не требует.
- Нахлёст сравнивается с наименьшим по п. 10.3.30 (20 диаметров, 250 мм, 0,4·α·l0): какая часть прочности использована, знает только расчёт. Доля стыков в одном месте
  входит в α.
- Находки идут и в `model_check`, со всеми полями. В `summary` и в проверку правок не идут, чтобы не замедлять их.

### Экран

Кнопка «Проверка арматуры» в правке модели: виды находок, места, касание показывает эти стержни в цвете среди бледного дома. Внизу списка — «И по СП 63», выбор
запоминается. «В замечания» кладёт до 50 мест одного вида в BCF.

### Проверено

- Рама из трёх колонн, балки и плиты (`tests/rebar_check.rs`): с правильной арматурой находок нет, а испорченная в одном месте даёт ровно одну находку нужного вида, и так для
  всех 16. Сдвиг, который предлагает программа, находку убирает.
- Пробный дом SIKKATU, 5227 стержней: найдены все 212 стержней по 12,5 м при прутке 11,7 м (и ещё 408 по 12,1 м в плитах). Стержни плит, балок и колонн там стоят друг в
  друге в 506 узлах. Время вместе с открытием файла и построением тел 1,1 с на двух ядрах x86-64, из них сама проверка 0,4 с.
- Двадцать случайных находок проверены отдельной программой: оси прочитаны из файла IfcOpenShell, расстояние посчитано заново. Совпали все двадцать, разница ровно
  на восемь процентов рёбер.
- 49 публичных файлов: ни одного падения. Найдено 26 позиций длиннее прутка, 35 с загибом круче п. 10.3.33 (норвежские файлы с оправкой 32 мм у Ø12–Ø14) и 9 видов
  столкновений.

**Не сделано.** На планшете не проверялось, время там не мерилось. На домах A и B проверка не прогонялась: SIKKATU пока не пишет их арматуру в IFC. Допуски укладки по
СП 70.13330, ACI 117 и EN 13670 сверены только по назначению, чисел оттуда в коде нет.

## 2026-12-25 — Позиции, ведомости и раскрой арматуры (ЖБ-3)

### Сверено

Что сказано в справке других программ (сами программы здесь не запускались):

- **Revit 2026 и 2027.** Одинаковые стержни одного раздела получают один номер. Номер удалённого стержня остаётся дырой, «Remove Gaps» убирает дыры и меняет остальные номера; после
  правки стержня его номер может смениться. У нас закреплённый номер остаётся, а исчезнувший не выдаётся снова.
- **Tekla Structures 2025.** Выгрузка BVBS 2.0 и 3.0: плоские и пространственные стержни, спирали, сетки. У нас BVBS 3.1, только плоские стержни.

О раскрое прутков, проволоке, подставках и фиксаторах на просмотренных страницах этих программ ничего нет; искать по их дополнениям не стали.

Источники: help.autodesk.com, «Modifying Reinforcement Numbering Sequences» и «Rule-Based Numbering» (2026, 2027); support.tekla.com, «Export to the BVBS format» (2025, 2026);
bvbs.de, Guideline 3.1 от 14.06.2021. Сами программы здесь не запускались.

**Формы.** ГОСТ 21.501-2018: форма 5 (поз., эскиз), форма 6 (марка элемента, классы, диаметры, всего). ГОСТ Р 21.101-2026: форма 7 (поз., обозначение, наименование, кол.,
масса ед., примечание); стандарт разрешает менять ширину граф. Обозначения сталей: ГОСТ 34028-2016 и ГОСТ Р 52544-2006.

**Как мерят заготовку в других странах.** BS 8666 тоже считает по оси, но округляет: для уголка A + B − 0,5r − d, у нас по дуге A + B − 0,43r − 1,21d. При Ø12 и r = 30 мм разница 0,5 мм,
поэтому отдельного правила не заведено.

### Как устроено

- **Длина стержня — длина заготовки** (`ifc_rebar.rs`): по оси, а острый угол считается согнутым на наименьшей оправке. Если длину говорит сам файл (`BarLength`) и тело с ней
  согласно, берётся она: числа дома SIKKATU не пересчитываются. Поэтому `takeoff`, карточка, ведомость и раскрой дают одно и то же. Поле `cut` из операции `rebar` убрано, оно
  стало равно `length`.
- **`number_rebar`** пишет номер каждой позиции в `SKT_Rebar.Position`, самый большой за всё время — в `SKT_Rebar.LastPosition` проекта.
- **`rebar_schedule`** (`ifc_bar_list.rs`): позиции, сталь, элементы, раскрой, покупки, изменения против прежней версии. Одинаковые элементы — одна строка.
- **Раскрой**: длинные вперёд, первый подходящий пруток. `least` — число прутков, меньше которого не хватит при любом раскрое. В пробном доме план отличается от него на 2 прутка
  из 43 (Ø6), 5 из 332 (Ø8) и 14 из 142 (Ø16: из-за кусков по 4,94 и 2,94 м пруток не заполнить). Искать способ сложнее незачем.
- Проволока: 0,3 м Ø1,2 мм на каждое место, где стержни касаются накрест. Подставки и фиксаторы — через метр, под стержнями плит и стен через 50 диаметров, если это меньше
  (правило BS 7973-2). 0,3 м — наше допущение, оно названо в ответе (`per_knot`).
- **Лист** (`bar_sheet.rs`): слои и стили те же, что у плана этажа, эскизы на слое `REBAR`. Хомуты по внутренним граням, остальные гнутые стержни по наружным.
- **BVBS**: одна строка на позицию, контрольная сумма 96 − (сумма байт mod 32). Стержни не в одной плоскости и с загибами разных радиусов в файл не входят и названы в `left_out`.
- `exact.rs`: синусы и углы для стержней, ведомостей и листов считает `libm`, а не система: на планшете и на компьютере последняя цифра одна. Крейт уже был в сборке через `hayro`.

### Проверено

- Пробный дом SIKKATU, 5227 стержней, 14 778 кг: ведомость за 0,6 с после открытия. Отдельный скрипт взял XLSX и ODS, которые выдало приложение, дал LibreOffice пересчитать
  формулы и сложил массы по диаметрам: разница с `takeoff` не больше 0,001 кг, ошибок в ячейках нет.
- Ручной пример: 6000, 5000, 4000, 3000 и 2000 мм из прутка 12 000 — два прутка, потери 16,7 %.
- Рифлёный Ø20 со сторонами 4000 и 400 мм — 4341 мм.
- `tests/rebar_schedule.rs`: раскрой покрывает все позиции, ни один кусок не длиннее прутка; номера остаются после удаления и копирования; номер исчезнувшей позиции не выдаётся снова;
  лист дважды даёт одинаковые байты; контрольные суммы BVBS.
- Изменённый тест: в `ifc_rebar.rs` длина уголка с острым углом теперь 4,385 м, а не 4,4: загиб отнимает 15 мм.

**Не сделано.** Файл BVBS на станке не проверялся, лист не открывался в AutoCAD и nanoCAD. Эскизов в таблицах нет, они на листе. Стык стержней длиннее прутка не
назначается: это решает проект. Сверки с `rebar.csv` и `cutlist.csv` SIKKATU нет, она их пока не выпускает.

## 2026-12-25 — Размеры, класс бетона, отверстия в плите (ЖБ-4)

### Сверено

По справке других программ и записям их пользователей (сами программы здесь не запускались):

| Что меняется | Revit | Tekla Structures | У нас |
|---|---|---|---|
| Толщина перекрытия | свойство типа, меняется сразу у всех экземпляров | — | один элемент, все с общим типом или профилем, все того же размера: вопрос задаётся до правки |
| Что стоит на месте | верх: смещение от уровня задаёт отметку верха. Толщину и смещение вместе не поменять: на форуме возврат с 350 на 300 мм дал около 80 ошибок | положение относительно опорной линии | верх, низ, середина или грань колонны выбираются в той же правке, шаг истории один |
| Соседи | конструктивное перекрытие вырезает из колонны свой объём само | — | никого не режем: ответ называет каждого и на сколько грань вошла или отошла; стены и колонны подводятся к грани по просьбе |
| Арматура | — | следует за деталью: расстояние до ближней грани остаётся («fixed adaptivity») или меняется вместе с размером | расстояние до ближней грани остаётся, хомуты меняют длину, меняется и длина заготовки |

Прочерк значит, что на прочитанных страницах об этом ничего нет.

Источники: help.autodesk.com, «Floor Type Properties» (2018), «Floor Instance Properties» (2017); forums.autodesk.com, «Changing thickness and offset of a floor at the same time» и «Stop Floor from Cutting
intersecting Columns and changing their Shape»; support.tekla.com, «Use adaptivity to modify a reinforcement» (2025), «Modify the adaptivity of reinforcement…» (2026).

**Что меняется вместе с размером в IFC.** Тело; `IfcMaterialProfileSet` или `IfcMaterialLayerSet`, если они называют размер; ограничивающий параллелепипед; `Qto_SlabBaseQuantities.Width`,
`GrossVolume`, `NetVolume`, `CrossSectionArea`, `OuterSurfaceArea`, веса (ifc43-docs.standards.buildingsmart.org, `Qto_*BaseQuantities`). У каждой программы свои наборы с теми же числами
(`BaseQuantities`, `PSet_Revit_Dimensions`), поэтому число узнаётся не по имени набора, а по тому, что оно равно прежнему размеру, площади или объёму. Чужие имена не гадаем: набор,
который делят несколько элементов, не трогается и назван в `old_size_in`.

### Как устроено

- **`ifc_prism.rs`**: тело из одного контура и направления, где его грани и как поставить их в другое место. Четыре прямых угла, нарисованные линией, — тот же прямоугольник. Форма или
  профиль, которые есть ещё у кого-то, копируются только тем, кто меняется (`Own`), вместе с цветом и слоем.
- **`ifc_resize.rs`**: `element_sizes` и `resize`. Ширина и глубина колонны считаются вдоль X и Y дома, у балки — ширина и высота. Плита SIKKATU сделана из нескольких `IfcSlab`: все части
  одного этажа с одной толщиной считаются одним перекрытием.
- **`ifc_bar_follow.rs`**: каждая точка стержня идёт за ближней гранью, крюк — за своим углом. Стержни с одной новой формой получают её на всех одну; тип остаётся своим, если у него нет
  других стержней, иначе заводится копия типа с новой длиной.
- **`ifc_concrete.rs`**: `set_concrete`. Материал в файле обычно один на весь каркас, внутри профилей и слоёв. Одному элементу делается свой, с цветом и плотностью прежнего, но без чисел прочности.
- **`ifc_hole.rs`**: отверстие в плите и фундаменте. Стержни не режутся: ответ считает, сколько их проходит через отверстие.
- **Паспорт**: `resize` и `set_concrete` пишут в `params` ровно то, что просили, а в `elements` — всех, кого правка изменила. `quick_report` отвечает `strength: "not_checked"` для элементов, которые
  изменились после расчёта, и в следующем сеансе тоже. Нагрузки и результаты, посчитанные для дома до правок, теперь «изменён», а не «другой дом», и после сохранения.
- **Дом SIKKATU**: ответ `save` перечисляет правки и говорит, что из них SIKKATU повторит (`repeats` в `folder.json`).

### Проверено

- Независимо, через IfcOpenShell: у каждого элемента первый размер увеличен на 20 мм, объём сравнён с ручным счётом, верх плиты стоит, выбранные наугад соседи не изменились, новых ошибок `validate` нет.
  Duplex: 8 плит и 7 фундаментов; FZK-Haus: 4 плиты и балка; дом SIKKATU: 8 плит, 8 колонн, 8 балок, 8 ростверков и 8 свай; чужая конструктивная модель: 8 плит, колонна, 5 балок, фундамент.
  Отверстия 600×400 мм и Ø300 мм: убыль объёма плиты сходится с ручным счётом в Duplex, FZK-Haus и доме SIKKATU, в том числе в ростверке.
  Отказы с причиной: тело не выдавлено (10), сечение не прямоугольник и не круг (11).
- Пробный дом, 24 колонны 300×300 → 400×400: 792 стержня, слой над каждым прежний до 0,01 мм, 696 хомутов длиннее на 400 мм, длина в типе та же, остальные 4435 стержней не сдвинулись. Сталь
  колонн 700 → 810 кг. Вся правка с проверкой файла 2,9 с, одна колонна без проверки 0,5 с.
- `tests/resize.rs`: числа, соседи, отмена возвращает те же байты, пробная правка говорит то же, что настоящая.

**Не сделано.** Размеры плана плиты и фундамента, L-образные и тавровые сечения. Крюки и хомуты, нарисованные гранями, а не осью, не гнутся заново: они сдвигаются целиком или остаются, их число
в ответе. Стержни у отверстия не перекладываются. Возврат дома из SIKKATU с той же толщиной не проверен: у неё этой части ещё нет.

## 2026-12-25 — Раскрой с меньшими обрезками, прутки разной длины, сверка с SIKKATU

### Как устроено

- **`cutting.rs`**: способ SIKKATU (`sikkatu-design/src/cutting.rs`, коммит `cbe3db52133303cdc1dda649329133032abe5b30`, та же лицензия): самый длинный кусок, а остаток прутка заполняется наилучшим набором
  из всех оставшихся. Рез берёт 5 мм. Рядом считается прежний способ «первый подходящий» с каждой длиной отдельно, и берётся план, где покупать меньше.
- **Прутки разной длины**: `stock` принимает список, в приложении пишут «10; 12». Каждому куску достаётся тот пруток, от которого меньше остаётся, в «Купить» у каждой длины своя строка.
- **Меры проверки как у SIKKATU**: до 2 мм стержни раздвинет рука (было 1 мм), просвет спрашивается с тех, что идут рядом дольше 0,5 м.

### Проверено

- Дома A и B из `tests/design/house-*.rebar.json` SIKKATU: стержни поставлены в модели тех же домов отдельным скриптом, 2373 и 2485 штук. Наша ведомость нашла те же позиции (34 и 49), длины и числа
  равны, а список покупок дома B совпал со списком SIKKATU во всех девяти строках. В доме A у Ø9 и Ø12 тоже, у Ø10 меньше на 31 пруток: 124 стержня пола по грунту в IFC положить не во что.
- Проверка этих домов не нашла ни одного пересечения, ни крутого гиба, ни короткого стыка. Замечания остались только к лестнице и к краю плиты.
- Пробный дом, 5227 стержней, пруток 11,7 м: Ø16 142 прутка, столько же, сколько прежним способом; из 6, 11,7 и 12 м обрезки Ø16 падают с 10,4 до 1,5 %.

**Не сделано.** Длины стержней вместе с раскроем не подбираются: чужой модели они уже заданы.

## 2026-12-25 — Раскладка арматуры по правилу (ЖБ-5)

### Сверено

По справке и статьям других программ (сами программы здесь не запускались):

| Что | Tekla Structures | Revit | Renga | У нас |
|---|---|---|---|---|
| Сетка плиты | набор на каждое направление и грань: сечение, форма, средняя кнопка мыши | «Area»: нарисовать контур, указать главное направление, завершить эскиз | стиль армирования у перекрытия | плита, «Уложить арматуру», «Что изменится», «Применить»: обе сетки сразу |
| Отверстие | модификаторы и наборы у кромки | режется только «Area», остальные стержни отверстия не видят; окаймление кладут отдельно | свой стиль у самого отверстия | сетка обрывается, П-стержни по кромке и добавки по сторонам кладутся сами; до 300 мм стержень проходит рядом целым |
| Длина прутка | «splitter» ставится рукой, у него же задаётся нахлёст | разбиение набора | — | делится сама, нахлёсты вразбежку |
| Бетон изменился | набор подстраивается; с версии 2026 его можно заморозить | стержни держатся за грани | — | стержни ложатся заново в том же шаге правки; закреплённые стоят |
| Занятое место | слои по порядку создания | — | — | каждый стержень ищет свободное место среди уже лежащих; не нашёл — об этом сказано числом |

Прочерк значит, что на прочитанных страницах об этом ничего нет. В nanoCAD BIM Строительство типовые каркасы создают встроенные плагины; подробностей на прочитанной странице нет.

Источники: support.tekla.com, «Create a rebar set» (2026), «How to split bars into stock lengths using splitters»; help.trimble.com, «New Freeze rebar sets command» (2026); help.autodesk.com, «Place Area Reinforcement»,
«Move Rebar in a Set» (2026); forums.autodesk.com, «Rebar in custom family components» (ответ Autodesk об отверстиях); help.rengabim.com, «Object reinforcement»; habr.com, статья 879152.

Нормы: СП 63.13330.2018, 10.3.2 (защитный слой), 10.3.5 (просветы), 10.3.6 (наименьшая арматура), 10.3.8–10.3.10 (шаг стержней), 10.3.12–10.3.15 (хомуты), 10.3.24–10.3.30 (анкеровка и нахлёст),
10.3.33 (гибы); СП 430.1325800.2018, 7.13 (отверстия больше 300 мм).

### Как устроено

- **`ifc_bar_rule.rs`**: правило элемента, слова и миллиметры те же, что в `design.json` SIKKATU. Нет правила — предлагается наименьшая арматура по СП 63 из диаметров, которые продаются. Прочность не считается,
  и ответ всегда об этом говорит. Поменяли число — рядом старая и новая площадь стали, меньшая помечена.
- **`ifc_bar_region.rs`**: сечение тела на высоте каждой сетки. Отверстия, выступы, косые края и плиты, залитые вместе, получаются из самого тела, а не из свойств.
- **`ifc_bar_lay.rs`**: каркасы. Плита и стена: сетки, добавки у отверстий, П-стержни. Колонна: лапки в фундаменте, перегиб 1:6 под перекрытием, выпуски, хомуты вне сеток плиты, шпильки. Линия балок: сквозные,
  над опорами, в пролётах, боковые, хомуты в два шага. Ростверк и столбчатый фундамент: корзина с кольцами, сетка лежит на головах свай.
- **`ifc_lay_rebar.rs`**: вся схема сначала складывается в памяти, в модель пишется только то, что стало другим. Порядок всегда один: фундаменты, колонны, плиты, стены, балки. Кому новые стержни мешают, тот ложится
  заново, а если стержню места не нашлось, один раз уступают те, кто лёг раньше. Стена, которую начертили сквозь колонну или сквозь угол другой стены, своих вертикальных стержней там не ставит.
  Правило стоит в элементе (`SKT_Rebar.Rule`), рядом отпечаток бетона (`Shape`) и соседи, по которым клали (`With`). После любой правки отпечатки сравниваются: сосед исчез или сдвинулся — стержни ложатся заново.
- **Рука человека**: сдвинутый стержень закрепляется сам, удалённый не возвращается, чужие стержни без «убрать их» не трогаются. `GlobalId` считается из имени, поэтому повторная раскладка не меняет ни байта.
- **Проверка** (`rebar_check`) раскладку не вызывает и судит по модели. Исправлено в ней: стержень точно на шве двух плит считался вне бетона; П-стержень у края принимался за надопорный; стержень плиты рядом со
  стержнем балки принимался за нахлёст; шаг сетки поверх балки со своими стержнями; у балок одной линии считались только стержни, записанные на саму балку.
- **CI**: образцы для тестов теперь хранятся между прогонами, занятый чужой сервер их больше не роняет. Суммы файлов проверяются, как и раньше.

### Проверено

- Дома A и B (без арматуры, бетонные колонны, балки, плиты и фундаменты), пробный дом со стенами сквозь колонны, AC20-FZK-Haus и Duplex (IFC2X3), всё по наименьшему правилу: 2857, 3630, 5435, 3213 и 3179 стержней,
  4233, 7340, 12214, 5067 и 7953 кг. `rebar_check` по СП 63 не нашёл ни одного замечания ни в одном доме.
- Сверка с раскладкой SIKKATU на тех же домах по её же правилам, кг у нас и у неё. Дом A: ростверки 231 и 224, колонны 684 и 671, балки 1132 и 1152, плиты 897 и 781. Дом B: колонны 788 и 791, балки 1106 и 1096, плиты
  1332 и 1171, фундаментная плита 3113 и 2702. В плитах и в ростверках разница больше 3 %: у плит отдельные П-стержни по краям, у SIKKATU концы сетки загнуты; у ростверков концы стержней выше на 5–10 мм.
- IfcOpenShell: новых ошибок в IFC4 и IFC2X3 нет, объём каждого стержня сходится с длиной и диаметром.
- Дом A, 2857 стержней: сдвиг колонны на 300 мм 0,8–1,2 с вместе с проверкой и записью файла, раскладка занимает около трети (x86). На планшете не мерилось; 0,3 с на правку не достигнуто.
- Плита с отверстием на экране: пять касаний (плита, «Правка», «Уложить арматуру», «Что изменится», «Применить»).
- `tests/lay_rebar.rs`: плита 8×10 м с отверстием, каркас по частям, толщина 200 → 220, отверстие добавлено и убрано, колонна сдвинута, сосед удалён, стены сквозь колонны, IFC2X3, круглая колонна, стена с дверью, отказы.

**Не сделано.** Лестничные марши. Добавочные сетки плиты над колоннами и в пролётах. Деление набора на два: закрепляется каждый стержень или весь элемент. Перекос больше полутолщины, балки с наклоном, L-образные колонны:
отказ с причиной. Г-стержней в углах стен нет: ставятся П-стержни у торца.

## 2026-12-26 — Листы: рамка, штамп, номера, общие данные (ЖБ-6)

### Сверено

По справке и статьям других программ (сами программы здесь не запускались):

| Что | Tekla Structures | Allplan | У нас |
|---|---|---|---|
| Чертёж по модели без шаблона | «AI Cloud Fabrication drawings»: по готовым чертежам прошлых проектов, загруженным в облако; нужны интернет и подходящая лицензия | — | всё считает планшет без сети: комплект AC20-FZK-Haus из трёх листов 0,35 с (x86) |
| Что потом правят руками | справка просит после клонирования всегда смотреть марки, виды и размеры, неверные размеры убирать; в 2025 и 2026 виды и размеры стали ложиться лучше | «AI Drafter» (Allplan 2027) сам расставляет подписи арматуры, чтобы меньше подчищать руками | каждая надпись ищет свободное место; готовый лист программа читает заново и сама называет надпись на надписи, пустую графу, проём без марки |
| Модель изменилась | программа следит, какие чертежи пора обновить | в чертежах элементов дописанное руками можно оставить | «лист устарел», что было и что стало; дописанное, сдвинутое и удалённое руками остаётся |
| Штамп для России | в среде Russia по ГОСТ 21.1101-2013 | — | форма 3 ГОСТ Р 21.101-2026 или свой штамп из DXF и DWG |

Прочерк значит, что на прочитанных страницах об этом ничего нет.

Источники: support.tekla.com, «Create fabrication drawings using AI and cloud collections» (2025, 2026), «What to check in cloned drawings» (2021), «Improved drawing automation» (2025), «Enhancements in drawing cloning» (2026),
«Как обеспечить актуальность чертежей?» (2022), «Заполнение основной надписи» (среда Russia, 2018–2026); pbctoday.co.uk, «From repetitive tasks to intelligent workflows» (Allplan 2027); help.allplan.com, «Advanced features for element plans».

Нормы: ГОСТ Р 21.101-2026 прочитан по скану: 4.2.3–4.2.5 (обозначения и номера), 4.3 (общие данные), 5.1, 5.2 (основная надпись, рамка), приложения Б, В и Е. На рисунке формы 2 в скане повторены графы формы 1, а текст Б.7 говорит о графе
«Обозначение», поэтому ширина граф (60, 95, 30) взята из ГОСТ Р 21.101-2020. Текст поправки, которая действует с 27.08.2026, найти не удалось.

### Как устроено

- **`assets/sheets/gost-r-21.101-2026.json`**: форматы, рамка, толщины линий, формы 3–6 с номерами граф, формы 1 и 2, слова на четырёх языках. Всё в миллиметрах бумаги. Файл написан так, чтобы его читали обе программы.
- **`sheet/place.rs`** (выбор места), **`pen.rs`** (линии, слова, размеры), **`table.rs`** (таблицы, которые переходят в соседний столбец и на следующий лист) вынесены из `plan_sheet.rs`, на них же теперь стоит лист арматуры.
- **`sheet/set.rs`**: общие данные, планы снизу вверх, ведомости арматуры. Лист берётся наименьший, масштаб на нём наибольший, при котором план, размеры и таблицы не теснят друг друга. Масштаб и название вида на чертежах здания не
  пишутся, оси подписаны слева и снизу, печать чёрная: так велит стандарт. Чего нет в модели и чего не сказал человек, остаётся пустым и попадает в замечания; подписи и даты программа не ставит.
- **`sheet/memory.rs`**: в самом чертеже (XRECORD `SIKKATU_SHEET`, есть и в DWG) лежит, из чего он сделан, и отпечаток каждого начерченного объекта. По нему видно, что дописал, сдвинул или удалил человек. Новый лист чертится внутри
  старого, работа человека остаётся; его надпись рядом с тем, что изменилось, названа отдельно, чтобы на неё посмотрели.
- **`sheet/own.rs`**: свой штамп из DXF или DWG. Графа узнаётся по имени атрибута или по номеру, люди по роли на любом из четырёх языков. Чего программа не знает, она спрашивает один раз. Атрибуты остаются атрибутами.
- **`sheet/check.rs`** читает готовый чертёж, а не то, из чего его сделали, поэтому видит и правки человека, и листы SIKKATU.
- Элемент, у которого после расчёта поменяли размер, отверстие или бетон, назван над штампом каждого листа, где он виден: «Прочность не проверена». Прочность при этом не считается.
- Лист в рамке `save_as_pdf` печатает на его бумаге и в его масштабе; `sheets_pdf` кладёт комплект в один файл.
- **Исправлено попутно**: дом SIKKATU не узнавался, потому что программа искала в `SKT_Element.id` число, а там слово («slb-1»). Из-за этого «Уложить арматуру» предлагала класть стержни, которые кладёт SIKKATU, а смена толщины
  не называла остальные плиты того же перекрытия. В тесте стояло придуманное число; теперь тест берёт настоящую модель SIKKATU.
- В заголовок чертежа пишутся его границы: без них LibreOffice Draw рисовал лист сжатым в точку.
- Синусы в рисунках размеров считаются одним и тем же кодом на x86 и ARM.

### Проверено

- AC20-FZK-Haus: PDF прочитан обратно, линии рамки, всех граф формы 3, боковых граф и формы 1 стоят на своих местах с точностью 0,1 мм; размеры в тесте выписаны из стандарта ещё раз, а не взяты из файла оформления.
- AC20-FZK-Haus, дом SIKKATU из образцов и дом с арматурой, на четырёх языках, с длинным названием объекта и графой заказчика: ни одной надписи на надписи и ни одной за рамкой. Duplex: два помещения без названия, так в самой модели.
- LibreCAD 2.2.0, LibreOffice Draw 24.2 и FreeCAD 1.0 открыли лист плана: размеры, таблицы и штамп на месте, рамка от 0 до 31500 × 22275 мм при 1:75. FreeCAD пропускает заливки: его чтение DXF их не умеет. ezdxf ошибок не нашёл.
- `tests/sheets.rs`: размеры в PDF, номера и отдельные документы, пустые графы, обновление с правками человека, DWG, свой штамп, непроверенная прочность, указания для дома SIKKATU, предупреждение на листе SIKKATU, одинаковые байты.
  `SheetsScreenTest.kt`: комплект с экрана, устаревший лист, обновление, архив, свой штамп.

**Не сделано.** AutoCAD, nanoCAD и BricsCAD здесь не запускались. LibreCAD не показывает кириллицу листа: шрифта Tahoma у него нет, а запасной без русских букв. Листы только альбомные. Форма 4 лежит в файле оформления, но первым её возьмёт
лист изделия; листы стен для завода остались как были. Марки проёмов считаются заново по всему дому: новое окно может сдвинуть номер соседнего. На планшете не проверено.

## 2026-12-26 — Рабочие чертежи арматуры (ЖБ-7)

### Сверено

По справке и статьям других программ (сами программы здесь не запускались):

| Что | SOFiSTiK Reinforcement для Revit | GRAITEC Advance Design | nanoCAD Конструкции PS | У нас |
|---|---|---|---|---|
| Откуда чертёж | из модели Revit; первый шаг по справке: поставить на лист нужные виды и разрезы | из каркаса, который посчитан; только после расчёта арматуры | статья называет программу 2D-решением: планы и разрезы армирует человек | из любой модели IFC со стержнями: виды, разрезы, масштаб и лист выбирает программа |
| Подписи и таблицы | марки, подписи и ведомости ставят на третьем шаге; есть инструмент, который подписывает стержни сам | таблица стержней и штамп входят в чертёж | спецификация, ведомость деталей и расход стали делаются сами | всё это на листе сразу |
| Проверка, что ничего не забыто | — | — | проверки по нормам при вычерчивании | программа читает готовые чертежи и говорит, каждый ли стержень модели на них есть |

Прочерк значит, что на прочитанных страницах об этом ничего нет.

Источники: docs.sofistik.com, «Get Started» (Reinforcement 2024); sofistik.com, «SOFiSTiK Reinforcement»; graitec.com, «Automatic engineering drawings – Advance Design»; habr.com, статья 837110 о nanoCAD Конструкции PS.

ГОСТ 21.501-2018 по пунктам, комплект дома A:

| Пункт | Что требует | Где | Сделано |
|---|---|---|---|
| 6.1.2 | общие данные, схемы, чертежи элементов, спецификации | листы 1–19 | да |
| 6.3.5 | оси, расстояния между ними, размеры, привязки, отметки, марки | схемы, листы 2–7 | да; ссылок на узлы нет, потому что нет листов узлов |
| 6.4.3 | контур, стержни толще контура, защитный слой, как соединены стержни | листы 8–17 | да |
| 6.4.4 | марки на схеме | листы 2–7 | да |
| 6.4.5 | один стержень вместо ряда, шаг и число на полке | плиты и стены | да |
| 6.4.6 | чертежи изделий, список прилагаемых документов | — | нет |
| 6.4.7 | ведомость деталей, размеры гнутых стержней | лист 18 | да |
| 6.5 | спецификация с разделом на каждую марку | каждый лист элементов | да; разделов «сборочные единицы» и «стандартные изделия» нет: сеток и закладных в этих моделях нет |
| 6.6 | расход стали по маркам | лист 19 | да |
| таблица 1 | масштабы | схемы 1:100, элементы 1:20–1:50 | да |

### Как устроено

- **`ifc_doc/ifc_drawings.rs`** раскладывает модель на то, что чертят: колонна, линия балок, плита, стена, фундамент. Балки на одной прямой это одна балка, плиты, которые льются сразу, одна плита. Одинаковые элементы получают одну марку:
  сравниваются контур и все стержни с точностью 5 мм. Как стержни попали в модель, здесь не спрашивают.
- Разрезы стоят там, где стержни меняются. Хомуты на виде сбоку собраны в зоны: `7×150=1050`; где хомут отступил от другого стержня, пишутся наименьший и наибольший шаг. Плита чертится двумя планами, наклонная в своей плоскости. У стены
  одинаковые сетки у обеих граней чертятся один раз с пометкой `2×`, разные двумя видами.
- **`sheet/steel.rs`** чертит вид, **`sheet/concrete.rs`** раскладывает виды по листам. Лист и масштаб берутся первые из списка, при которых подписи почти не ложатся на линии; если тесно везде, берётся то, где теснее всего меньше. Лист
  крупнее берётся, когда на нём помещается больше элементов, чем он больше.
- **`sheet/scheme.rs`**: схемы свай, фундаментов, колонн и стен, балок и плит. Элемент без арматуры тоже на схеме, с пометкой «без арматуры». Таблица рядом говорит, на каком листе чертёж марки. В модели без осей размеры даны между
  серединами колонн, и на листе это сказано.
- **`sheet/ready.rs`**: готовый лист узнаётся по рамке и форме 3. Ему ставится номер, пустые графы заполняются, написанное другим остаётся. Дом SIKKATU чертит сама SIKKATU, поэтому для него программа только собирает её листы.
- В каждой линии стержня записано, какие стержни модели она показывает, во всех одинаковых элементах. По этим записям программа считает стержни на готовых чертежах.
- Память листа знает место каждого вида: дописанное рядом с видом едет вместе с ним.
- **Исправлено попутно**: из бетона не вычитались проёмы. Проверка арматуры и ведомость считали стену с окном сплошной; теперь у таких стен и плит меньше и объём, и контур.

### Проверено

- Шесть домов с арматурой: A, B, проверочный дом, AC20-FZK-Haus, Duplex и дом из патча 1. Таблицы готовых DXF прочитаны другой программой (ezdxf) и сложены: у всех 400 позиций число, диаметр, класс и длина как в модели, стержней 23 541 из
  23 541. Каждое слово чертежей есть в PDF.
- Каждый стержень каждого из шести домов есть хотя бы на одном чертеже. Надписей на надписях и за рамкой нет.
- Время на x86: дом A 1,4 с (19 листов), дом B 1,6 с (21 лист), FZK-Haus 4,5 с (15 листов).
- 70 файлов трёх домов ezdxf проверил без ошибок. LibreOffice Draw 24.2 открыл лист балок и схему.
- `tests/working_drawings.rs` читает готовый DXF простым разбором пар «код, значение»: каждый стержень в одной строке спецификации и на листе, подписи рядов плиты складываются в спецификацию, каждый элемент на схеме, ссылка ведёт на лист с этой
  маркой, проём вычтен, одинаковые байты, четыре языка, готовые листы. `SheetsScreenTest.kt`: комплект одной кнопкой, готовые листы добавлены по одному и убраны.

**Не сделано.** Чертежей сеток, каркасов и закладных отдельными листами нет, поэтому «Прилагаемые документы» пусты. Листов узлов нет: они в следующем патче. Комплектов КЖ из открытых источников найти не удалось, сверка шла только с ГОСТ.
Готового листа SIKKATU с рамкой ещё нет: сбор проверен на наших листах без нашей записи. AutoCAD, nanoCAD и BricsCAD не запускались. На планшете не проверено.

## 2026-12-26 — Опалубка: площадь и чертежи (ЖБ-8в)

### Сверено

По справке и статьям других программ (сами программы здесь не запускались):

| Что | Tekla Structures, Form face creator | SOFiSTiK BiMTOOLS для Revit, Formwork Areas | Formwork Tools для Revit | У нас |
|---|---|---|---|---|
| Какие грани считать | решает человек: лишние грани, например верх и места примыкания, он исключает сам | борта и днища двумя числами; угол, с которого грань считается бортом, задают | щиты строятся по граням сами | борта и днища; верх, грани на грунте и места, где бетон касается бетона, убираются сами |
| Проёмы | можно считать площадь и поверх проёмов | можно не учитывать | — | кромки проёма считаются, пустое место нет |
| Модель изменилась | — | числа сами не обновляются | — | считается заново при каждом вопросе, лист говорит, что устарел |
| Что не выходит | — | — | кривые элементы не поддержаны, часть граней может быть пропущена | круглое тело считается по граням, на которые оно разбито |

Прочерк значит, что на прочитанных страницах об этом ничего нет.

Источники: support.tekla.com, «Form face creator (for pours)»; docs.sofistik.com, «Formwork Areas» (BiMTOOLS 2024 и 2026); marketplace.autodesk.com, «Formwork Tools» (5D VDC Services).

Нормы: ГОСТ 21.501-2018, 6.4.2 (чертёж общего вида монолитной конструкции: оси и расстояния, наружные размеры, отметки, отверстия); СП 70.13330.2012, таблица 5.11 (при какой прочности снимать опалубку).

### Как устроено

- **`ifc_doc/ifc_skin.rs`**. В модели балка проходит сквозь плиту, колонна сквозь балку, а льётся всё одним телом. Поэтому каждый кубометр принадлежит одному элементу: сначала плите, потом балке, колонне, стене. Поверхность того, что
  осталось элементу, хранится плоскими кусками; объём это сумма по граням, тела заново не строятся. Плоскость делит объём так же, это понадобится для швов.
- **`ifc_doc/ifc_formwork.rs`** меряет грани, которые смотрят вбок и вниз, минус всё, чего касается другой бетон. Под фундаментом и под колонной щитов нет, над проёмом в стене есть. Свая льётся в грунт. Элемент, про который в модели
  сказано, что он сборный, не считается.
- Колонна на два этажа льётся до каждого перекрытия: на листе этажа стоит её часть с высотой, площадью и бетоном этой части.
- **`sheet/forms.rs`**: лист на фундаменты и на каждый этаж. План с размерами сечений у марок, отверстия перечёркнуты и подписаны, два разреза с отметками, таблица площадей и бетона. Разрез ставится там, где он проходит через отверстия и
  поперёк балок, и не идёт вдоль балки или стены.
- В ведомости объёмов новая группа «Опалубка» по видам элементов. Запас к ней не прибавляется: щиты оборачиваются.
- **Исправлено попутно** (в версиях этого ещё не было): на схеме этажа, который ниже следующего на 1,2 м и меньше, стояли стены и колонны следующего. Плита, на которой что-то стоит, теперь этаж, даже если этажа в модели нет. Контур, срезанный
  вплотную к углу треугольника, иногда не замыкался. Китайские примечания не переносились на новую строку.

### Проверено

Тела шести домов объединены другой программой (ifcopenshell и manifold3d), и её поверхность сравнена с нашей:

| Дом | Бетон, м³: объединение / у нас | Борта, м² | Днища, м² |
|---|---|---|---|
| A | 62,083 / 62,083 | 221,54 / 221,54 | 166,69 / 166,58 |
| B | 152,948 / 152,947 | 233,21 / 233,22 | 257,66 / 257,60 |
| проверочный | 215,434 / 215,434 | 680,17 / 680,17 | 394,44 / 394,39 |
| AC20-FZK-Haus | 78,504 / 78,504 | 403,03 / 403,05 | 7,56 / 7,56 |
| Duplex | 133,663 / 133,663 | 214,86 / 214,86 | 313,45 / 313,45 |
| дом из теста | 96,909 / 96,909 | 267,92 / 267,92 | 115,72 / 115,72 |

- Если бетон сложить по элементам, как он нарисован, у дома A выходит 64,24 м³: на 2,15 м³ больше, чем льётся.
- Расхождение днищ до 0,1 м² даёт наклонная крыша: там, где она почти касается балки, щель меньше миллиметра считается касанием.
- Каркас из теста посчитан руками по размерам: фундаменты, колонны, балки, плита с отверстием, стена. Числа совпали с точностью 0,005 м².
- Таблицы готовых DXF прочитаны ezdxf и сложены: площади и бетон сходятся с моделью до 0,01. Ошибок в файлах ezdxf не нашёл, все слова чертежей есть в PDF.
- Время на x86: опалубка дома A 0,4 с, комплект дома A с опалубкой 1,6 с (22 листа). На больших моделях ведомость стала дольше: Clinic (19 МБ) 3,2 с вместо 1,3 с.

**Не сделано.** По захваткам площадь пока не делится: швы бетонирования в следующем патче. Закладных на чертеже нет, их ещё нет в модели. Щиты, стойки и нагрузка на них не считаются. `formwork.csv` SIKKATU ещё не вышел, сверки с ним нет.
AutoCAD, nanoCAD и BricsCAD не запускались. На планшете не проверено.

## 2026-12-26 — Захватки и рабочие швы бетонирования (ЖБ-8б)

### Сверено

По справке других программ (сами программы здесь не запускались):

| Что | Tekla Structures | Revit, Parts | Allplan | У нас |
|---|---|---|---|---|
| Что льётся за раз | части одной марки, которые касаются друг друга и отнесены человеком к одной очереди, сливаются в одно тело | элемент делят на части по линии или по осям и уровням | — | находится само: сваи, фундаменты, на каждом этаже колонны со стенами, потом перекрытие |
| Где шов | человек указывает точку, две или несколько; если тело не разделено до конца, шов показан ошибочным | человек рисует линию | — | касание; шов сам встаёт в ближайшее место, которое разрешает СП 70, и говорит, почему сдвинут |
| Стержни | делятся отдельным инструментом, который ставит человек; сам он делит по длине стержня в продаже | при делении части с арматурой её стержни удаляются | есть команда «разделить стержни», в справке назван и этот случай | нахлёст у шва появляется сам, без шва стержни снова целые |
| Модель изменилась | шов подстраивается | — | — | шов идёт через то, что есть сейчас, стержни перекладываются |
| IFC | тела заливок и швы как `IfcBuildingElementProxy`, только IFC4 | — | — | группы `IfcGroup` с элементами и объёмом, шов как `IfcVirtualElement`; IFC2x3 и IFC4 |

Прочерк значит, что на прочитанных страницах об этом ничего нет. Проверки места шва по норме не нашлось ни на одной из них.

Источники: support.tekla.com, «Pours», «Create a pour break», «Splitter properties», «Auto Splitter», «Exporting into IFC»; help.autodesk.com, «Create and Divide Parts», «Reinforcing Concrete Parts»; help.allplan.com, «Reinforcement» (новое в 2021). В IFC класса для
заливки нет: запрос о нём открыт в buildingSMART/IFC4.3.x-development, № 28.

Нормы: СП 70.13330.2012, п. 5.3.12 (с изменением № 8, действует с 04.07.2026): плоскость шва перпендикулярна оси балки и поверхности плиты; швы разрешены у верха фундамента и низа балок и плит, в отдельных балках в средней трети пролёта, в плоской
плите в любом месте параллельно меньшей стороне, вдоль главных балок в двух средних четвертях пролёта; бетонировать дальше при прочности 1,5 МПа.

### Как устроено

- **`ifc_doc/ifc_pour.rs`** (`pours`). Стадии идут снизу вверх: сваи, фундаменты, для каждого этажа колонны со стенами до низа перекрытия, потом перекрытие. Плоскость шва делит поверхность каждого тела, как в прошлом патче делили её этажи, поэтому
  сумма захваток равна бетону дома. Что касается друг друга в одной стадии, льётся вместе; что не касается, но лежит с той же стороны всех швов, тоже. Стены кольцом один шов не делит: программа говорит, что нужен второй.
- **`ifc_doc/ifc_joint.rs`** (`add_joint`, `swap_joint`). Запрещённые места считаются отрезками поперёк шва: у каждой балки вне средней трети, вдоль балок вне двух средних четвертей, столбчатый фундамент, 1,5 м до соседнего шва. Из остального берётся ближайшее
  место с точностью до сантиметра от края плиты. Плоскость хранится как место самого шва, поэтому копия этажа берёт его с собой.
- **Стержни.** Шов входит в то, по чему раскладка узнаёт, что бетон изменился. Первая захватка выпускает стержни на нахлёст, каждый второй на 2,3 нахлёста: в одном сечении соединено не больше половины. Стержни второй захватки ложатся рядом. Стержень, которому с
  одной из сторон не хватает длины, проходит целиком. Стержни балок проходят целиком: стык в середине пролёта пришёлся бы на самое нагруженное место.
- **Листы.** На опалубочном листе шов с привязкой, номера захваток по обе стороны и таблица «Захватки», на листе арматуры плиты тот же шов. Разрез не ставится на линию шва.
- **Экран.** «Правка» → «Захватки бетонирования»: список с кубами, запасом, опалубкой и сталью, касание подсвечивает элементы; «Раскрасить по захваткам». У плиты, балки и стены «Рабочий шов»: касание места, проба с ответом, куда он встал, потом «Применить».
- **Исправлено попутно** (в версиях этого ещё не было): в IFC4 несколько стержней ссылались на одно представление формы, а стандарт даёт его одному изделию; теперь у каждого своё, форма по-прежнему общая. Добавочный стержень у отверстия терялся, когда рядом лежал стык:
  место между стержнями искалось с лишним запасом. Этаж модели, на котором ничего не стоит, больше не делит колонны. Проба
  раскладки называла новыми старые замечания, когда стержни переложены: теперь новое то, чего стало больше мест или стало хуже.

### Проверено

Части каждого элемента вырезаны другой программой (ifcopenshell и manifold3d) теми же плоскостями и сравнены с нашими:

| Дом и шов | Частей | Наибольшая разница в части, м³ | Сумма захваток / объединение, м³ | Отсечка, м²: у нас / там |
|---|---|---|---|---|
| A, перекрытие поперёк | 10 | 0,0004 | 62,083 / 62,083 | 0,648 / 0,648 |
| A, перекрытие вдоль | 14 | 0,0004 | 62,083 / 62,083 | 1,320 / 1,320 |
| A, два шва крестом | 24 | 0,0004 | 62,083 / 62,083 | 0,648 и 1,320 / те же |
| A, крыша | 10 | 0,0008 | 62,083 / 62,083 | 2,950 / 2,950 |
| B, фундаментная плита | 2 | 0,0000 | 152,947 / 152,948 | 5,040 / 5,040 |
| B, крыша | 14 | 0,0003 | 152,947 / 152,948 | 3,548 / 3,548 |
| AC20-FZK-Haus, плита | 2 | 0,0000 | 78,504 / 78,504 | 2,000 / 2,000 |
| Duplex, крыша | 2 | 0,0002 | 133,663 / 133,663 | 3,640 / 3,640 |
| проверочный, перекрытие | 10 | 0,0005 | 215,434 / 215,434 | 2,820 / 2,820 |

- Каркас из теста посчитан руками: пять захваток, шов сдвинут с 1,00 на 2,07 м (треть пролёта 5,6 м), объёмы, отсечка и заказ сошлись до 0,001.
- Стержни прочитаны ifcopenshell до шва и после: ни одна из линий, что шли через это место, не пропала (десять швов в четырёх домах, 12–150 линий в каждом). `rebar_check` по СП 63 новых стыков с ошибкой не нашёл. В Duplex появились два замечания о шаге:
  226 мм при 200, у отверстия, где и раньше было 225.
- Файлы со швами, нахлёстами и группами прошли проверку ifcopenshell с правилами стандарта в IFC2x3 и IFC4: 0 замечаний.
- Время на x86: `pours` дома A 0,46 с вместе с открытием, `add_joint` с раскладкой 23 элементов и записью 0,98 с. Clinic (19 МБ) 2,9 с. В модели без бетона ответ сразу.

**Не сделано.** Шов всегда вертикальный и прямой, одна плоскость на всё перекрытие: ступенчатых, горизонтальных в высоких стенах и шва на 20–30 мм ниже плиты у высоких балок нет. Чужие стержни и стержни балок через шов не режутся, длина выпуска названа. Фундаментные балки и
плита одной стадии считаются одной захваткой. Когда плиту удлинили, плоскость шва на экране остаётся прежней ширины, на чертеже она верная. Сроки, прогрев и число дней не считаются. Захватки в файле не обновляются сами, список говорит, что они устарели.
AutoCAD, nanoCAD и BricsCAD не запускались. На планшете не проверено.

## 2026-12-26 — Арматура на стройке (ЖБ-9)

### Сверено

Что умеют программы, которыми арматуру собирают и принимают на стройке:

| | BAIAS (iPad с лидаром) | ANDPAD, проверка арматуры | Tekla Structures и Trimble Connect | Adept: Стройконтроль | Здесь |
|---|---|---|---|---|---|
| Порядок сборки | – | – | модель и очередность укладки видны на планшете | – | шаги для каждого элемента составляет программа: что первым, сколько стержней какой позиции, картинка |
| Что проверяется | измеряет сама: число, диаметр (по одному стержню), шаг, защитный слой, нахлёст | электронные метки и доска на фото, исправления, журнал | – | замечания с фото и видео, предписания | пять–восемь пунктов с числами модели и допуском, ответ с фото и голосом |
| Связь с моделью | – | проба с данными BIM вместе с Taisei | да | – | ответ помнит числа, для которых дан, и помечается, когда модель другая |
| Цена ошибки | – | – | – | – | из файла результатов SIKKATU: сколько нагрузок элемент держит, если стержень забыт или хомуты реже |
| Без сети | отчёт собирается в облаке | облачная служба | облачная служба | – | всё, вместе с отчётом |

Прочерк значит, что на прочитанных страницах об этом ничего нет. Измерять стержни камерой программа не умеет: числа человек сверяет рулеткой. В пробе BAIAS на 11 колоннах, плите и стене (Бюро развития Хоккайдо)
шаг измерен с ошибкой в среднем 4–5 %, наибольшая 18 %, и заняло это примерно на 8 минут дольше, чем вручную.

Источники: apps.apple.com, BAIAS (id1636601901); cbr.mlit.go.jp, R04-03; hkd.mlit.go.jp, jtfkjs0000002v4o; thebridge.jp, 2024-12, и PR Times, 2025-04-12, об ANDPAD; tekla.com, «How Tekla supports on-site rebar work»;
apps.apple.com, Adept: Стройконтроль (id1612051866).

Нормы:

- СП 70.13330.2012, табл. 5.10: продольные стержни и сетки ±1/4 шага и не больше 50 мм, хомуты ±1/25 высоты сечения и не больше 25 мм, нахлёст не короче чем на 5 %, защитный слой по его толщине и размеру сечения.
  5.16.17–5.16.21: принимается каждый элемент, пять измерений на 10 м. 5.16.18: чистота стержней. 5.16.24: акт до бетона.
- Приказ Минстроя России 344/пр от 16.05.2023, приложение 3: рекомендуемый образец акта освидетельствования скрытых работ. Из него взят состав последней страницы отчёта.
- Требования к работам в Таиланде по техническому заданию университета SWU: связанную арматуру смотрят перед каждым бетоном и ещё раз, если она долго лежала; каждое пересечение связано. Чужих допусков в программе нет.

### Как устроено

- **`ifc_doc/ifc_site.rs`**. Элемент – то же, что на рабочих чертежах: тело, балки одной линии, плиты, которые льются вместе; марки те же. Каждый стержень попадает в один шаг по тому, как он лежит: нижняя и верхняя сетка по слоям снизу вверх,
  П-образные, подставки, выпуски; у балки сквозные верхние, хомуты, нижние, над опорами; у колонны выпуски, все хомуты на них, вертикальные, хомуты по меткам; без выпусков каркас вяжется лёжа. Лестница раскладывается в плоскости своей плиты.
  Шаг – тот, с которым лежит большинство, рядом сказано, где он другой. Хомуты собраны в участки, каждый хомут в одном из них.
- **`site.rs`**: слова на четырёх языках, проверки и допуски, ответы. Ответ – замечание BCF с меткой `site-check:…`, в метке отпечаток чисел. Верный закрыт, неверный открыт; закрытое замечание значит, что исправлено.
- **Цена ошибки** берётся из блока `design` файла результатов. Файла с этим блоком от SIKKATU пока нет, блок прочитан по договорённому виду; без него всё работает, чужой дом и повреждённый файл не показывают ничего.
- **`plot/site_report.rs`**: PDF без чертежа, запись файла вынесена из печати чертежей в общие функции. Фамилии, даты и подписи программа не спрашивает и не пишет.
- **Экран.** «Правка» → «Арматура на стройке»: список по порядку стройки, шаги с яркими стержнями на модели, проверка, отчёт. Окраска по запросу теперь может прятать элементы, раньше экран это пропускал.
- **Исправлено попутно** (в версиях этого ещё не было): у столбчатых фундаментов и свай в закупке не было фиксаторов; целое число из-за округления получалось на один больше.

### Проверено

- Дома A и B, FZK, Duplex и проверочный: 178 элементов, 18 258 стержней. Число стержней каждого диаметра в шагах каждого элемента совпало с тем, что прочитала из файла другая программа (ifcopenshell), защитный слой снизу совпал у 12 плит.
- В тестах числа посчитаны руками: плита, балка, колонна, колонна на выпусках, лестница; сумма по шагам равна ведомости.
- Ответы: другое число стержней в модели делает ответ устаревшим, метка переживает запись в BCF 3.0 и обратно.
- Дом A: список за 1,5 с, отчёт со всеми шагами, 99 страниц и 229 картинок, за 14 с на сервере.
- Библиотека выросла на 0,62 МБ, в сжатом виде на 0,22 МБ.

**Не сделано.** Измерения камерой нет. Запись голоса в PDF не вкладывается, назван номер замечания. Порядок сборки один для каждого вида элемента. Колонна во всю высоту дома – один каркас, как в модели. Готовая форма акта не печатается,
только сведения для неё. На планшете не проверено, APK собирает CI.

## 2026-12-26 — Закладные детали и узлы (ЖБ-8а)

### Сверено

По справке других программ (сами программы здесь не запускались):

| Что | Tekla Structures | Revit | Allplan | У нас |
|---|---|---|---|---|
| Откуда берётся закладная | компонент по точке на грани, сама деталь – пользовательская из каталога | семейство «пластина с анкерами», инструменты для сборных панелей | каталог закладных модуля сборных изделий | палитра: касание бетона |
| Длина анкеров | задаёт человек в детали | задаёт семейство | задаёт каталог | считается по бетону за гранью и норме анкеровки, при нехватке места появляются пластины на концах |
| Арматура рядом | в «Embedded anchors (8)» есть настройка «обходить арматуру» | – | в каталоге есть настройка «вырезать арматуру» | сначала ищется место между стержнями, потом хомуты и сетка отходят, ни один стержень не режется; без закладной они возвращаются |
| Чертёж | – | размеры закладных на чертеже сборной панели | номера и списки закладных на листе элемента | привязка на опалубочном листе, ведомость с местом каждой, чертёж изделия с формой 4 |

Прочерк значит, что на прочитанных страницах об этом ничего нет.

Источники: support.tekla.com, «Embed (1008)», «Embedded anchors (8)», «Creating standard embeds for global use», исправление TSAC-6118; help.autodesk.com, «Examples of Dimensioning Mounting Parts on Precast Shop Drawings»; help.allplan.com, «Fixture», «Modeling precast elements, parameters», «Legends for the element plan».

Нормы и пособия:

- Методическое пособие по стальным закладным деталям (Минстрой, 2019), раздел 10: пластина от 6 мм, анкеры от 6 мм, глубина анкера с пластиной на конце не меньше 60–90 мм по диаметру и не меньше 10d, слой бетона от 30 мм, анкеры классов A240, A400, A500 диаметром 8–25 мм.
- Рекомендации НИИЖБ 1984 года, п. 5.5 и табл. 5: между анкерами из стали A-III не меньше 5d, до края бетона 3,5d, толщина пластины к диаметру анкера не меньше 0,65.
- Пособие к СНиП 2.09.03, табл. 1: болт с отгибом 25d в бетоне, 6d между осями, 4d до края; с плитой 15d, 8d и 6d. Размеры и обозначение болтов по ГОСТ 24379.1-2012, табл. 3 и Б.1.
- СП 63.13330.2018, п. 10.3.24: длина анкеровки прямого стержня.
- ГОСТ 21.501-2018: 7.2.3 (обозначение изделия `…-КЖ.И-МН1`), 7.1.8–7.1.13 (что есть на чертеже изделия), 7.1.16 (изделия в прилагаемых документах), форма 6 и А.10 (сталь закладных в ведомости расхода, покупные болты туда не входят).

### Как устроено

- **`ifc_doc/ifc_embed.rs`** (`add_embed`). Грань ищется по телу элемента за вычетом всего, что к ней прижато. Место берётся по сетке в сантиметр от края грани: ближайшее, где помещается пластина, выдержаны расстояния до края и анкеры никого не задевают. Как сделана деталь, записано
  в `SKT_Embed`, привязка к бетону – `IfcRelConnectsElements`, поэтому она едет, копируется и удаляется вместе с ним, а при новой толщине остаётся заподлицо. IFC2x3 и IFC4.
- **Стержни.** Закладная не входит в то, по чему раскладка узнаёт об изменении бетона: соседние элементы не перекладываются. Отходят только хомуты и стержни сеток, не дальше 60 мм, а откуда стержень ушёл, записано у него самого.
- **Углы стен.** Узлы показали, что стены в углах и примыканиях до сих пор не были связаны: П-образные стержни стояли только на свободном торце. Теперь торец стены, которая встречает другую, входит в неё П-образными стержнями до дальней грани.
- **`rebar_check`**: четыре новых кода. Анкеры проверяются вместе с пластинами на концах.
- **`ifc_doc/ifc_nodes.rs`, `sheet/nodes.rs`**. Узел – сечение через место, где элементы сходятся: опирание на фундамент, перекрытие, встреча стен. Бетон и стержни берутся из модели как есть, одинаковые места – один узел с числом мест, схемы расположения на него ссылаются.
- **`sheet/embeds.rs`**: ведомость, привязка от осей, чертёж изделия на A4 со спецификацией. Масса закладных входит в ведомость расхода стали.
- **Экран.** «Правка» → «Элементы» → «Закладные»: форма, касание бетона, проба с ответом, куда встала деталь и что стало со стержнями, потом «Применить» или «Другое место». Касание проходит сквозь стержни.
- **Исправлено попутно** (в версиях этого ещё не было): схема расположения писала «без арматуры» у элементов со стержнями, когда их листов в комплекте нет; сумма из ничего записывалась как `-0.0`.

### Проверено

- Закладные поставлены в случайные места готовых домов с арматурой. Дом A: 60 попыток, 26 встали, остальным отказано с причиной (кирпичная стена, нет места, тонкий бетон). Дом B: 60 попыток, 14 встали. В среднем 0,5 с на закладную вместе с открытием и записью файла.
- Анкеры и пластины этих 40 закладных сверены со стержнями по файлу другой программой (ifcopenshell): 176 анкеров и 114 пластин против 2857 и 3630 стержней. Больше чем на 2 мм задевают стержни пять закладных, те же пять назвала программа и при установке, и в проверке.
- Стены: дом FZK (13 стен, 14 узлов) и Duplex (7 стен из бетона) уложены заново, `rebar_check` по СП 63 не нашёл ничего.
- Файлы с закладными прошли проверку ifcopenshell с правилами стандарта: в IFC2x3 и IFC4 новых замечаний нет.
- Комплект дома A с закладными: 27 листов и 9 чертежей изделий на четырёх языках, замечаний к листам нет, 2,7–3,0 с.
- Массы, места и привязки в тестах посчитаны руками.

**Не сделано.** Несущая способность закладной не считается, об этом сказано на экране и на чертеже. Столиков, упоров и гнутых пластин нет, анкеры только прямые и под прямым углом к пластине. Стержни из других программ и продольные стержни балок и колонн не отходят: программа
говорит, что нужно другое место. На сваях, лестницах и в домах SIKKATU закладная ставится, а её стержни остаются на месте. Края проёмов видны на листах плит и стен, отдельного узла у них нет. Нет и узла площадки лестницы: арматура лестниц ещё не укладывается. Вуты, капители и консоли ждут дома, где они нужны. AutoCAD, nanoCAD и
BricsCAD не запускались. На планшете не проверено.

## 2026-12-28 — Листы: новый лист не считается изменённым руками

На только что начерченном комплекте экран писал «Руками: изменено 1», хотя листа никто не касался. Прошли по экранам приложения проверочный дом: так было у 2 листов из 12 и у 4 из 22, на листе балок
у семи размеров.

Лист помнит вид каждого своего предмета от начала вида, в котором предмет стоит. Рамка вида кончается там, где кончается надпись крайнего размера, поэтому середина надписи лежит ровно на границе. Число,
записанное в файл и прочитанное снова, отличается в последнем знаке: размер оказывался за рамкой, отсчитывался от угла листа и не узнавался. Числа на листах от этого не менялись, но при другом
расположении вида на листе такой размер мог остаться на старом месте. Граница вида теперь шириной 0,001 мм.

**Проверено.** `nobody_has_touched_a_new_sheet` чертит полные комплекты трёх моделей на двух языках, читает их снова и ждёт, что ни один предмет не назван работой человека; без исправления он падает.
На двух проверочных домах из 32 листов ложных отметок не осталось. Лист, начерченный до исправления, тоже узнаётся верно: запись в нём не менялась.

**Не сделано.** APK здесь не собирался, на планшете не проверялось.

## 2026-12-28 — Комплекты по разделам, штамп другой формы, слои стен, марки, вес стали

**Комплекты по разделам.** Буква в начале имени готового листа (`A-01`, `S-01`, `R-04`) — это раздел. У каждого раздела своя марка, свои общие данные со своей ведомостью листов и нумерация с единицы
(ГОСТ Р 21.101-2026, 4.2.3–4.2.5 и таблица В.1). Планы программы идут с `A` (АР), всё, что она чертит по бетону, — с `S` (КЖ). `R` — крыша: КМ, когда стропила в модели стальные, иначе КД. Марки можно
задать свои. В общих данных первого раздела стоит ведомость основных комплектов. Листы раздела идут по номерам в именах файлов, когда бы их ни добавили; лист с тем же именем заменяет прежний. Без
готовых листов с буквами комплект прежний, один.

После новой нумерации ссылка «R-07» на чужом листе вела бы не туда: в комплекте этот лист уже третий. Поэтому в ведомости листов, в графе «Примечание», стоит имя файла, а текст с записью `sheet:R-07` в
XDATA `SKT` получает нынешний номер листа, и из другого раздела — с маркой (`КД-2`).

**Штамп другой формы.** Раньше программа искала графы формы 3 на том месте, где они должны быть, даже если там чужой штамп: её слова ложились рядом с ним. Теперь форма узнаётся по верхней и левой линии
(185 × 55 мм), кто бы её ни начертил. Чужой штамп остаётся как есть, название листа берётся из него, а экран говорит, что номер не вписан. Если в углу пусто, форма 3 чертится. Графы 2, 3 и 6 готового
листа, которые пусты, заполняются из модели, как на своих листах.

**Слои стен.** Утеплитель и облицовка бывают отдельными элементами (`IfcCovering`, связь `IfcRelCoversBldgElements`). Раньше сдвинутая стена уходила без них, после удаления стены они висели в воздухе, у
копии терялась связь, а план показывал одну стену в 100 мм. Теперь слои сдвигаются, поворачиваются, копируются (и с этажом) и удаляются вместе со стеной, держатся её грани, когда меняется толщина, и
получают те же проёмы, что и стена: окно добавили, сдвинули, изменили или убрали — контур слоя чертится заново. Слой, у которого тело не из вытянутого контура, остаётся как был, и программа говорит,
сколько таких. План этажа режет слои, крайние размеры идут по ним. В «Сведениях» стены слои названы с материалом и толщиной.

**Марки.** Две колонны с одинаковыми стержнями получали разные марки, если отгибы внизу смотрят в разные стороны: сбоку закругление отнимает у прямой части 35 мм, спереди — нет. Сравнивается полная
высота стержня. Забивная свая получает `Св`, а не `См`: её делает завод. То, что стержень показан на готовом листе, тоже идёт в счёт полноты чертежей.

**Вес стали.** Стальные колонны, балки, стропила и пластины в ведомости объёмов считаются в килограммах (7850 кг/м³). Объём тонкого профиля больше не округляется до сложения: у стальной
крыши проверочного дома двенадцать стропил давали 0,053 м³ вместо 0,058, а шесть коротких стоек 0,006 м³ вместо 0,003.

**Ещё исправлено.** При удалении элемента с закладной ответ называл только закладную.

**Сверено.** Два чужих листа (1:75 и 1:15, свой штамп 180 × 30) и дом со слоями: 28 стен, 56 слоёв. Объёмы слоёв после каждой правки проёма посчитаны руками; сдвиг, поворот, удаление, копия стены и
копия этажа проверены на ошибки модели: новых нет. Вес полос 40 × 3 мм: 0,942 кг/м на 34,704 м — 32,7 кг, программа даёт 32,6. ГОСТ 21.101-97, 4.2.8 о ведомости основных комплектов.

**Проверено.** Новые тесты: разделы и ссылки, штамп другой формы и пустой угол, шесть тестов слоёв стены, марки колонн и свай, вес стали, названные при удалении элементы; на экране — раздел со своей
маркой. Библиотека выросла на 0,17 МБ, в сжатом виде на 0,06 МБ.

**Не сделано.** Слои стены, разделённой на две, остаются за первой частью. Два разных профиля с одинаковыми габаритами стоят в ведомости одной строкой, вес у неё общий. Стержни лестниц и дополнительные
стержни над колоннами для чужих моделей. APK здесь не собирался, на планшете не проверялось.

## 2026-12-28 — Готовые листы крыши целиком: пять исправлений

Проверены полный комплект из 11 листов стальной крыши, такой же из 13 листов деревянной и дом, где под площадкой лестницы стоят две бетонные стойки. Ссылки на листы, список на листе общих данных и
номера верны. По дороге нашлось пять ошибок у нас.

- **Скрещённые связи назывались повтором.** Проверка модели сравнивала габариты, а у двух лент крест-накрест они одинаковы. Совет был «удалите одну из них». Теперь сравниваются углы тел.
- **Забивные сваи шли в заказ бетона.** Их делает завод. В проверочном доме это 8,39 м³ из 39,3. Сваи с `CAST_IN_PLACE` и сваи, о которых модель молчит, считаются как раньше.
- **Опалубка между телами одного элемента.** У балки с выступом сбоку считались и обе грани, которыми они соприкасаются. Лишнего было 0,48 м² на двух выступах.
- **Элемент без материала пропускался молча.** Лестница без материала не входит ни в бетон, ни в опалубку: неизвестно, из чего она. Теперь программа говорит, что и сколько не вошло.
- **Название листа.** Если название в чужом штампе мельче номера листа, вместо него бралось `R-03`.

**Сверено.** Балка 3,60 × 0,25 × 0,40 м с выступом 0,30 × 0,225: сбоку 3,26 м², как посчитано руками. Дом со стойками: у балки с двумя выступами 3,00 м², без них 2,64, разница 2 × 0,18.

**Проверено.** Тесты на каждую из пяти ошибок: без исправления падают.

**Не сделано.** Марки и арматура стоек под площадкой: это тела той же лестницы, отдельных элементов в файле нет.

## 2026-12-28 — Проверка сборки на планшете: шесть исправлений

Сборка `v1.5.0-31` прошла на планшете список из 80 шагов на двух домах, с арматурой и без. Ни разу не закрылась. Числа сошлись. Не сошлось вот что.

- **Просмотр листов был пустым или старым.** Страницы читались один раз, при входе на экран. После «Начертить» справа ничего не было, после «Обновить листы» и после смены языка оставались прежние листы.
  Теперь файл читается заново, как только он записан, и видна та же страница. Сами листы и PDF были верны.
- **«Считаю арматуру…» и «Считаю, что изменится…» не уходили с экрана.** Ответ уже был, а строка ещё висела, и казалось, что программа считает минуты. `Host.read` получил `busy`: строка уходит вместе с ответом, если за это
  время не сказано что-то другое.
- **Цвета захваток не показывались**, если до этого что-то было подсвечено касанием строки. Подсветка важнее цветов, и снять её можно было только кнопкой «Показать всё». Теперь выбор цвета сам её снимает, вид остаётся прежним.
- **Бетон нельзя было выбрать, пока стержни в цвете.** Палец проходил сквозь бледное, а элемент, выбранный раньше или через API, тут же терял выбор. Теперь под пальцем сначала ищется цветное, и только если его там нет, берётся бледное.
  Выбранное бледное подкрашено. Если выбран стержень не из показанной позиции, цвет возвращается всем.
- **Чужой лист «Общие данные» вытеснял наш.** Так и задумано для комплекта, где все листы чужие. Среди наших листов он теперь просто ещё один лист, а ведомость листов остаётся нашей.
- **Отказ в размере говорил о метрах**, а поле в миллиметрах: «Размер может быть от 10 до 20000 мм (0,01–20 м)».

**Проверено.** Тесты `SheetsScreenTest`, `ConcreteScreenTest`, `BarsScreenTest`, `PourScreenTest`, `working_drawings.rs`, `resize.rs`: без исправлений падают. Шейдеры собраны и опробованы в WebGL 2 на трёх прямоугольниках:
сквозь бледный находится цветной за ним, рядом с цветным сам бледный, скрытый не находится.

**Не сделано.** Касание на самом планшете.

## 2026-12-28 — «Прочность не проверена» остаётся в сохранённой модели

Рамка на листе бралась из журнала правок. Журнал живёт, пока модель открыта, и ложится в паспорт рядом с файлом обмена. Если модель сохранить как обычный файл и открыть снова, журнала нет, и листы выходили без
предупреждения, хотя плиту после расчёта никто не считал.

- **Отметка теперь в самом элементе**: набор `SKT_Strength`, свойство `Checked`, значение «нет». Пишется тем же шагом, что и правка, поэтому «Отменить» убирает и её. Набор свой, стандартные `Pset_` не тронуты.
- **Какие правки**: размер, бетон, отверстие, сдвиг и поворот, новые элементы и копии, арматура. К прежним добавлены копия этажа, элемент из палитры и сдвиг стены по нормали.
- **Кто снимает.** Программа «да» не пишет никогда. Это делает человек в карточке элемента, строка «Прочность: проверена после последней правки». Следующая правка возвращает «нет».
- **Сравнение моделей** отметку изменением не считает: само изменение и так названо.
- Модели, сохранённые раньше вместе с паспортом, читаются по-прежнему.

**Проверено.** `tests/sheets.rs`: модель сохранена в другое место и открыта без паспорта, все листы те же, отметка есть у одной плиты. Без исправления тест падает. В проверочном доме после смены толщины одной плиты предупреждают
12 листов из 23, после смены бетона у всего каркаса все 23.

**Не сделано.** Стержень, который удалили или сдвинули отдельно от плиты, саму плиту не помечает.

## 2026-12-29 — Лестницы, стержни над колоннами, второе касание, тайский язык

### Колонна, которую не выбрать пальцем

На планшете карточка тонкой колонны при «По диаметру» не открылась с трёх попыток. Колонна 30 см стоит заподлицо между стенами: на экране ей остаётся несколько миллиметров, и палец берёт соседнюю стену. Сам выбор цветного и бледного
работает верно, это проверено на шейдерах.

- **Касание того же места ещё раз** выбирает следующий элемент под пальцем: сначала те, что стоят по лучу, затем те, что в пределах 10 dp рядом. Строка внизу говорит «2 из 4 под пальцем».
- Срезанное сечением и скрытое не считаются. Стержни остаются за своим способом: касание, позиция, все стержни элемента.

### Арматура лестниц

Форма читается из тела, кто бы его ни начертил: сечение вдоль марша, нижняя грань по частям, толщина плиты под внутренними углами ступеней. Площадки, отлитые вместе с маршем, входят в него.

- **Нижние стержни** идут по низу, **верхние** от обоих концов на 25 % длины (число меняется, 50 и больше: по всей длине), **поперечные** внутри обеих сеток.
- **Во входящем углу стержни скрещиваются.** Гнутый по такому углу стержень при натяжении выпрямляется и выкалывает бетон. Поэтому стержень каждой части проходит за угол до дальней грани и вдоль неё на длину анкеровки.
- **Концы заводятся в соседние плиты** прямо или с отгибом по горизонтали, смотря где больше бетона. Если там лежат стержни перекрытия, вся сетка марша уходит вглубь на 5–25 мм.
- **Отказы**: винтовая или повёрнутая в одном теле лестница, низ ступенями, слишком тонкая плита. Отдельные площадки остаются без стержней, их число названо.
- **Лист лестницы**: марш сбоку с сечением по середине, ступени «7×300=2100» и «9×150=1350», отметки, толщина плиты, позиции с шагом, разрез 1–1 и спецификация. Раньше лестница рисовалась сверху, и стержни сливались.

### Стержни над колоннами

- Там, где плита висит на колоннах без балок, поле «Добавочные над колоннами» задаёт диаметр, шаг и вынос. Стержни ложатся между стержнями сетки, в её слоях. Под колоннами на плите фундамента они внизу.
- **Вынос без числа**: 0,3 пролёта в свету от грани колонны с округлением вверх до 50 мм (ACI 318-19, 8.7.4.1.3, верхние стержни надколонной полосы). СП 63 и СП 430 такого числа не дают, там вынос берётся из расчёта.
- Колонна удалена: её стержни уходят тем же шагом.

### Тайский язык

- Интерфейс (все строки), сообщения ядра, листы, ведомости, отчёты, палитра, README. Новые строки теперь пишутся на пяти языках, тесты это проверяют.
- **Имена помещений взяты из словаря SIKKATU**, поэтому эскиз с тайскими именами читается и там. Наш разбор тоже их знает, вместе с составными: «ห้องนอนใหญ่» это спальня.
- Знаки тона не считаются буквами, поэтому теги штампа сравниваются после одной и той же очистки.

### Прочность

- **Стержень, который удалили или сдвинули отдельно**, теперь помечает свой элемент как непроверенный.
- `IfcStair` добавлен к классам, прочность которых считают.

**Сверено.** Лестница пробного дома (4,20 м, 15 ступеней 200 × 280): 64 стержня, 56,2 кг, проверка по СП 63 без замечаний. Лестница с двумя площадками между двумя перекрытиями с арматурой: 82 стержня, ни одного без места, замечаний нет.
Плита 10,4 × 8,4 м на девяти колоннах: вынос 1,40 м вдоль длинного пролёта и 1,10 м вдоль короткого (0,3 × 4,6 и 0,3 × 3,6 с округлением), Ø16 через 200 к сетке Ø10 через 200 дают 13,98 см² на метр.

**Проверено.** `tests/lay_rebar.rs` (лестница, отказы, колонны, фундаментная плита, листы, отметка), `MeshRayTest`, `ViewerLookTest`, `LayScreenTest`, `ResourceStringsTest`, `CoreMessagesTest`, комплекты листов на пяти языках: слова не лежат друг на друге и
не выходят за рамку.

**Не сделано.** Лестницы с поворотом и забежными ступенями, балочные и на косоурах. Руководство в PDF, ролики и страница магазина на тайском. Перевод не читал носитель языка: `tools/export_translation_csv.py --lang th` выдаёт таблицу для проверки.
Второе касание на самом планшете.

## 2026-12-29 — Касание рядом с элементом, «Найти элемент», прогулка по дому, лестницы с поворотом

### Почему колонна и стержень «не выбирались»

Выбор считал только точное попадание: круг в 6 px. На экране 3392 × 2400 колонна при «По диаметру» занимает несколько миллиметров, и касание приходилось на 50–120 px в стороне от неё. Числа карточек и листов при точном касании совпали с моделью.

- **Касание рядом** берёт ближайший элемент в пределах 24 dp (`Touched.kt`): сначала цветные, затем бледные. Мимо всего строка внизу говорит «Здесь пусто» и ведёт к списку.
- **Кнопка «Другой (2 из 4)»** в карточке берёт следующий элемент под пальцем. Второе касание того же места делает то же.
- **«Найти элемент»** в «Виде»: список с поиском по имени, марке, этажу, виду и GlobalId (`find` по словам, `ElementFinder.kt`). Стержни одного имени в одном элементе стоят одной строкой с числом. Слова видов берутся из языка интерфейса.
- Найденный элемент показан крупно: камера ищет сторону, с которой он виден, на свободном от карточки месте. Закрытый стенами светится сквозь них, стержень линией в 6 px: волос в 1,5 px на стене не виден.
- **«Только» и «Вписать»** показывают крупно то, что осталось на экране. При «Только: Колонны» с «По диаметру» вписывалась вся модель: бледные не входили в рамку, и рамка была пустой.

### Прогулка

`WalkMode.kt`, `WalkWorld.kt`, `Walker.kt`, `WalkPlan.kt`. Человек: глаза 1,6 м, рост 1,8 м, половина ширины 0,25 м, шаг вверх до 0,45 м.

- **Начало** перед входной дверью в 8, 4 или 2 м от неё, там, откуда до двери есть прямой свободный путь. Без этого условия началом становилась внутренняя дверь, видимая через окно.
- **Ходьба**: джойстик, клавиши W A S D и стрелки или касание пола. По касанию путь ищется вокруг стен (A\* по сетке пола), и точка, куда не пройти, названа.
- **Стены, колонны, балки, мебель не пускают**, скольжение вдоль них остаётся. Двери открываются в 1,6 м от человека. Если над головой меньше 1,8 м, строка говорит, сколько там.
- **Этаж и комната** стоят над картинкой. Комнаты даёт новый запрос `rooms`: `IfcSpace`, а где их нет, контуры между стенами.
- На телефоне прогулка открывается из «Вида», на планшете есть ещё и кнопка.
- Верх балки, лежащий в плите, мерцал: на ходу грани одной плоскости разводятся по глубине.

### Лестницы с поворотом

- **Марши находятся по нижним граням**: каждая наклонная плоскость это марш, её направление и ширина его направление и ширина. Тело режется вдоль марша в пяти местах. Одно тело или несколько, значения не имеет. Забежные ступени таких плоскостей не дают, отказ остаётся.
- **В общей площадке** стержни одного марша лежат над стержнями другого. Поперечные идут через всю площадку.
- **Лист**: каждый марш сбоку со своей стороны (у Г-образной второй вид развёрнут), стержни другого марша в площадке показаны точками. Разрез 1–1 не идёт вдоль второго марша. Линии между двумя телами одной лестницы не рисуются.
- **«Арматура на стройке»** считает шаги по маршам, сумма по шагам равна числу стержней.
- **Свои лестницы теперь плита 150 мм под ступенями** с площадками той же толщины. Раньше это были блоки до пола: бетона и опалубки получалось в несколько раз больше, а арматуру в них не уложить.
- Грань между двумя телами одного элемента больше не считается опалубкой и не даёт ложного «защитный слой 6 мм».

**Сверено.** Руками для лестницы в 15 подъёмов по 188,27 мм, проступь 255 мм, ширина 1 м. Г-образная: бетон 1,0899 м³, стоящая опалубка 5,002 м². П-образная: 1,2549 м³ и 5,332 м². Ядро даёт 1,090 / 5,002 и 1,255 / 5,332.
В пробном доме: 101 стержень в Г-образной и 114 в П-образной, проверка по СП 63 без замечаний, и с Ø14 через 120 с верхними Ø12 на всю длину тоже. Та же лестница одним телом получает те же 101 и 114.
Прогулка по двум пробным домам прошла на настоящем OpenGL ES в размерах планшета и телефона: от входа по комнатам и на лестницу. В обоих домах над лестницей стоит балка, и подъём там кончается словами о высоте над головой. По Г-образной лестнице, поставленной в том же доме, подъём до второго этажа пройден; то же проверяет `WalkTest`.

**Проверено.** `tests/find_and_rooms.rs`, `tests/lay_rebar.rs` (лестницы с поворотом, одно тело, бетон и опалубка), `TouchedTest`, `KindWordsTest`, `WalkTest`, `WalkScreenTest`, `ViewerLookTest`, `OrbitCameraTest`.

**Не сделано.** Забежные ступени, лестницы на косоурах и балках. Руководство в PDF, ролики и страница магазина ещё не показывают прогулку. На самом планшете касание и ходьба не проверены.

## 2026-12-29 — Выпуск 1.6.0: документация целиком, пять исправлений

**Выпуск.** versionName 1.6.0, versionCode 19, `changelogs/19.txt` и страница магазина на пяти языках (тайская новая), рецепт F-Droid на `v1.6.0`, раздел 1.6.0 в `CHANGELOG.md`.
В начале раздела коротко главное и четыре ролика; `tools/release_notes.py` ставит картинкам полный адрес, иначе на странице выпуска их не видно.

### Документация

- **Руководство: 56 страниц вместо 42, на пяти языках.** Новая глава «Железобетон»: увидеть стержни, уложить, проверить, ведомость и раскрой, размеры, захватки, рабочие чертежи, стройка по шагам, проверка перед бетоном. Ещё пять страниц: прогулка, «Найти элемент», часы солнца, стены и комнаты с любого плана, PDF как чертёж. Все картинки сняты заново.
- **README**: четыре новых ролика (прогулка, арматура, рабочие чертежи, стройка), в первой анимации прогулка и арматура. У тайского README свои ролики, раньше стояли английские.
- **Студия** (`docs/guide/studio`) снимает на тайском. Буквы Noto Sans Thai без латиницы и цифр, поэтому строка пишется двумя шрифтами. Прогулка в ролике идёт тем же поиском пути, что и касание пола. Дом с арматурой тяжёлый: 1,4 млн треугольников, при 7 ГБ памяти страницы главы снимаются по одной.

### Исправлено

- **README внутри приложения обрывался.** Строка ресурсов Android держит не больше 32 767 байт, а README был 35 938 по-русски и 44 355 по-тайски. Сборка писала об этом `string too large` и шла дальше. Теперь это файл `res/raw*/readme.md`. Тест `noStringIsTooLongForThePackage` смотрит все строки всех языков.
- **Новый шаг стержней иногда не ложился.** Когда стержни соседа отходили и элемент укладывался второй раз в той же правке, бралось старое правило из модели, и экран говорил «Стержни уже так и лежат». Плита пробного дома, низ через 120 вместо 150 мм: 776 стержней, новых 86, сталь 3702,6 → 4166,7 кг.
- **Найденные стержни оказывались под легендой.** Камера вставала, пока панель «Правка» ещё уезжала, и считала её место занятым: на планшете оставалось 581 px ширины из 1280. Теперь уходящая панель места не занимает.
- **Стержни, которые заходят в соседа, названы до укладки**: сколько их, в какой элемент и до скольких метров. Выпуски лестницы в плиту на 0,42 м выглядели на модели как ошибка. В ответе `lay_rebar` это поле `into`.
- **«Здесь не пройти: высота прохода только … м»** вместо слов о высоте над головой.

**Проверено.** `tests/lay_rebar.rs` (`bars_that_go_on_into_a_neighbour_are_told`, `a_new_step_is_laid_beside_a_stair`), модульный тест `what_is_laid_once_more_keeps_the_rule_that_is_asked_for`, `BarsScreenTest`, `LayScreenTest`, `ResourceStringsTest`. Страницы руководства просмотрены на пяти языках.

**Не сделано.** Забежные ступени, лестницы на косоурах и балках. Переводы на тайский и китайский не читал носитель языка.

## 2026-12-30 — Патч 19: арматура из файла SIKKATU: цена ошибки стройки, марки, раскрой

Начато с проверки выпуска SIKKATU, в модели которого вся арматура дома: 3378 стержней, 94 позиции. Открывается за 0,08 с, масса 5609,167 кг против 5609,2 в файле, бетон 70,454 м³ против 70,408, проверка геометрии без замечаний. Ниже то, что было не так у нас, и то, чего мы из файлов не брали.

### Цена ошибки стройки

Блок `design.parts` в `model.results.json` говорит для каждого элемента, сколько нагрузок он удержит после каждой ошибки.

- **«Расчёт» → «Ошибки стройки»**: дом раскрашен по худшей ошибке в каждом элементе или по одной выбранной, границы цвета 1, 1,2, 1,5 и 2 нагрузки. Ниже список самых чувствительных мест, касание ведёт к элементу. В ядре это `mode: "mistakes"`.
- **«Арматура на стройке»**: цена ошибки стоит у той проверки, которая её находит, и отдельным списком у элемента. В общем списке назван остаток, если он меньше 1,5.
- Прочность по-прежнему считает только SIKKATU, числа берутся из файла как есть. Без блока режима нет.

### Сталь дома

- **Длины прутков** (`stock_mm`) и **классы стали** (`SD40` = `A400`) идут в ведомость, раскрой и проверку сами. Длина, которую человек ввёл сам, главнее. Раньше приложение всегда слало 11,7 м, даже если её никто не вводил.
- **Класс бетона** читается и из описания материала: у бетона с именем `fc' 240 ksc` класс `B25` стоит рядом. Раньше такой нахлёст судили по наименьшей длине 250 мм, теперь по прочности: 311 мм.
- **Модель без хомутов или без стержней** (`options.rebar`, `left_out` в `manifest.json`): об этом сказано на стройке, в ведомости и в проверке, с причиной.

### Исправлено

- **Марка из файла остаётся.** 14 элементов дома получали нашу марку вместо марки SIKKATU (вместо C1 «Км1»). Элементы сравнивались строкой из округлённых чисел, и разница в 1–6 мм давала другую строку. Теперь сравниваются места стержней с допуском 10 мм, со всех сторон, с которых элемент можно начертить. Левый и правый элемент пары с одной маркой идут одним чертежом, на листе сказано, сколько из них зеркальных.
- Если под одной маркой в самом файле разные стержни, второй вид получает букву (`C1a`), и программа говорит об этом. В образце таких марок три.
- **Кольцо на середине высоты ростверка** у части ростверков считалось стержнем, который огибает край.
- **BVBS**: мелкие хомуты пропускались. Их концы проходят рядом, на диаметр в сторону, и на короткой стороне это больше 0,03 рад. Теперь мерится, насколько хомут выходит из плоскости, а не угол.
- «Парапет» и «Пол по грунту» вместо «Стена» и «Плита».

**Сверено.** Строки BVBS в файле SIKKATU: контрольные суммы всех 94 верны, 76 строк совпали с нашими до знака. Остальные отличаются на 1 мм округления или оправкой 22,5 против наших 22 и 23, у двух хомутов концы записаны двумя сгибами по 90° против одного в 180°. Правка марок не изменила ни одного образца в `tests/golden`.

**Проверено.** `tests/site.rs` (марки, зеркальная пара, кольцо, цена ошибки, длины прутков, модель без хомутов), `tests/results.rs` (`what_a_mistake_leaves_is_shown_on_the_house`), `tests/rebar_schedule.rs`, `tests/rebar_check.rs`, `ResultsScreenTest`, `SiteScreenTest`, `SteelScheduleTest`. Без исправлений эти тесты падают.

**Не сделано.** Роль стержня (`SKT_Rebar.Role`) не читается: место стержня говорит то же. Руководство в PDF ещё не показывает «Ошибки стройки». На планшете не проверено.

## 2026-12-30 — Патч 20: готовые листы дома: комплект, ссылки, сверка с моделью

Начато с проверки листов двух пробных домов SIKKATU после PR 6.4: 19 чертежей, планы, кровля, фасады, разрезы, окна и двери, участок, оси. Рамку, штамп и бумагу наша программа узнала на всех, замечаний на готовых листах, кроме пустых граф, нет. Ниже то, что мы делали с ними не так, и то, чем не пользовались.

### Комплект

- **План не чертится второй раз.** Готовый лист раздела `A`, на котором есть четыре пятых стен, проёмов и помещений этажа по `guid:`, и есть план этого этажа. Померено на двух домах: у своего плана совпадает от 0,88 до 0,98, у остальных листов не больше 0,56. `own_plans: true` чертит наш план всё равно.
- **Листы находятся сами**: `drawings/*.dxf` рядом с моделью или `A-01….dxf` прямо возле неё. `about: true` называет их с хешем файла, `ready: "beside"` берёт в комплект. По хешу видно, что рядом лежит более новый лист, чем в комплекте.
- **Штамп**: объект, здание, стадия и организация берутся из готовых листов, если на всех написано одно и то же. Фамилии не берутся никогда.
- **Марки окон и дверей из `Tag`** на нашем плане, в таблице проёмов и в ведомости объёмов. Правило то же, что у бетона: буквы и до трёх цифр. Проём без марки получает номер, которого нет среди данных. Revit и Archicad пишут в `Tag` свой длинный номер, такой маркой не считается: проверено на десяти файлах других программ.

### Лист и модель

- **Лист говорит, что устарел.** По плану этажа сверяются стены, колонны и окна: `moved` (дальше 30 мм), `gone`, `new`. Стены, начерченные одним контуром, сверяются по углам: угол стены из модели должен лежать внутри контура или на нём. На 19 листах и на листах кровли двух домов ложных находок нет.
- Лист, у которого больше половины элементов модели неизвестны, от другого дома: `other_house`.
- **ZIP выпуска не рассыпается**: нагрузки, результаты, `manifest.json` и листы остаются рядом с моделью. Раньше они терялись, а каждый лист попадал в список файлов отдельно. Для модели из списка файлов приложения ядро теперь ищет их возле самого файла, а не возле копии, с которой работает экран.

### Ссылки

- **Номер листа ведёт на лист** на экране и в PDF: ведомость листов, марки разрезов и узлов, слова «на листе 7». Откуда: `sheet:` и новое `no:` в XDATA `SKT`.
- **Лист ↔ 3D**: касание стены или окна называет элемент и показывает его в модели; у элемента в 3D есть «На чертежах», лист открывается с обводкой. Операции `sheet_links`, `sheet_at`, `map` у `sheets_pdf`.

### Исправлено

- Имя листа внутри предложения («на листе A-30») не менялось на номер в комплекте. Исходные слова остаются в записи `said:`, поэтому следующая нумерация идёт от них.
- Номер листа у марки разреза отъезжал от неё на 8 мм, когда `A-30` становилось `9`.
- 7,935 м² писалось как 7,93: ближайшее число машины чуть меньше. Теперь 7,94.
- Указания об арматуре попадали в общие данные раздела АР.
- Масштаб 1:50,0000253 у готового листа теперь 1:50.

**Сверено.** Revit пишет в PDF ссылки между листами, Archicad тоже, но без перехода к модели; из листа в 3D и обратно водит BIMx, отдельная программа просмотра. Код, таблицы и рисунки оттуда не брались.

**Проверено.** `tests/house_sheets.rs`, `HouseSheetsScreenTest`, `SheetsScreenTest`; наборы обоих домов напечатаны в PDF и просмотрены.

**Не сделано.** Сами готовые листы программа не исправляет: новый лист даёт та программа, которая его начертила. Номера помещений (101, 102) есть только на листах SIKKATU, в IFC их нет, и наш план пишет имя из модели. Руководство в PDF новые экраны не показывает. На планшете не проверено.
