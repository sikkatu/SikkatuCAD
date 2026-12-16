// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The sheets of the walls for the factory of the panels: a DXF drawing in millimetres, one sheet per wall under the
//! one before. A sheet has the elevation of the wall (seen from the right of its axis), the openings of its doors and
//! windows, the openings of runs and their sleeves with marks, dimensions from the start of the wall and from the
//! floor, and the table of the marks with the number of each on this wall.
//!
//! Marks are of the whole drawing: one mark is one sleeve (outside, wall, length, material) or one size of an
//! opening without a sleeve, wherever it is. A sleeve is drawn by its outside (the opening) and its inside; an opening
//! without one by its outline crossed.
//!
//! Text is in the language asked for (en, es, ru, th, zh). The text style is TrueType Tahoma, which has Latin, Cyrillic,
//! Greek and Thai, so that a CAD program shows the Thai words.

use std::collections::BTreeMap;

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::io::dxf::DxfWriter;
use acadrust::tables::DimStyle;
use serde_json::{json, Value};

/// The words of a sheet in a language.
fn words(lang: &str) -> &'static [(&'static str, &'static str)] {
    match lang.get(..2).unwrap_or("en").to_ascii_lowercase().as_str() {
        "ru" => &[
            ("title", "Развёртка стены"),
            ("view", "Вид справа от оси стены (у наружной стены — снаружи)"),
            ("mark", "Марка"),
            ("element", "Наименование"),
            ("size", "Размер, мм"),
            ("qty", "Кол."),
            ("note", "Примечание"),
            ("sleeve", "Гильза"),
            ("round", "Отверстие круглое"),
            ("rect", "Отверстие прямоугольное"),
            ("door", "Проём двери"),
            ("window", "Проём окна"),
            ("opening", "Проём"),
            ("length", "длина"),
            ("thickness", "толщина"),
            ("systems", "Системы: "),
            ("n1", "Размеры в миллиметрах."),
            ("n2", "По горизонтали — от начала оси стены, по вертикали — от пола этажа."),
            ("n3", "Круглые отверстия и гильзы — до центра."),
            ("n4", "Гильзы закладываются до бетонирования; отверстие — по наружному диаметру гильзы."),
            ("ps", "Г"),
            ("po", "О"),
        ],
        "th" => &[
            ("title", "รูปด้านผนัง"),
            ("view", "มองจากด้านขวาของแกนผนัง (ด้านนอกสำหรับผนังภายนอก)"),
            ("mark", "รหัส"),
            ("element", "รายการ"),
            ("size", "ขนาด (มม.)"),
            ("qty", "จำนวน"),
            ("note", "หมายเหตุ"),
            ("sleeve", "ปลอกท่อ"),
            ("round", "ช่องเจาะกลม"),
            ("rect", "ช่องเจาะสี่เหลี่ยม"),
            ("door", "ช่องประตู"),
            ("window", "ช่องหน้าต่าง"),
            ("opening", "ช่องเปิด"),
            ("length", "ความยาว"),
            ("thickness", "ความหนา"),
            ("systems", "ระบบ: "),
            ("n1", "หน่วยเป็นมิลลิเมตร"),
            ("n2", "แนวนอนวัดจากจุดเริ่มแกนผนัง แนวตั้งวัดจากระดับพื้นของชั้น"),
            ("n3", "ช่องเจาะกลมและปลอกท่อวัดถึงจุดศูนย์กลาง"),
            ("n4", "ฝังปลอกท่อก่อนเทคอนกรีต ช่องเจาะเท่ากับเส้นผ่านศูนย์กลางภายนอกของปลอกท่อ"),
            ("ps", "S"),
            ("po", "O"),
        ],
        // С31: the Spanish of Mexico (muro, vano, camisa, cota)
        "es" => &[
            ("title", "Alzado del muro"),
            ("view", "Visto desde la derecha del eje del muro (por fuera en un muro exterior)"),
            ("mark", "Marca"),
            ("element", "Elemento"),
            ("size", "Medida, mm"),
            ("qty", "Cant."),
            ("note", "Nota"),
            ("sleeve", "Camisa"),
            ("round", "Vano redondo"),
            ("rect", "Vano rectangular"),
            ("door", "Vano de puerta"),
            ("window", "Vano de ventana"),
            ("opening", "Vano"),
            ("length", "longitud"),
            ("thickness", "espesor"),
            ("systems", "Sistemas: "),
            ("n1", "Cotas en milímetros."),
            ("n2", "En horizontal: desde el inicio del eje del muro; en vertical: desde el piso del nivel."),
            ("n3", "Vanos redondos y camisas: al centro."),
            ("n4", "Las camisas se colocan antes de colar el concreto; el vano es el diámetro exterior de la camisa."),
            ("ps", "C"),
            ("po", "V"),
        ],
        "zh" => &[
            ("title", "墙体立面图"),
            ("view", "从墙轴线右侧看（外墙为外侧）"),
            ("mark", "编号"),
            ("element", "名称"),
            ("size", "尺寸 (mm)"),
            ("qty", "数量"),
            ("note", "备注"),
            ("sleeve", "套管"),
            ("round", "圆形洞口"),
            ("rect", "矩形洞口"),
            ("door", "门洞"),
            ("window", "窗洞"),
            ("opening", "洞口"),
            ("length", "长度"),
            ("thickness", "厚度"),
            ("systems", "系统："),
            ("n1", "尺寸单位为毫米。"),
            ("n2", "水平方向自墙轴线起点，竖直方向自本层地面。"),
            ("n3", "圆形洞口和套管标注至中心。"),
            ("n4", "套管在浇筑混凝土前预埋，洞口为套管外径。"),
            ("ps", "S"),
            ("po", "O"),
        ],
        _ => &[
            ("title", "Wall elevation"),
            ("view", "Seen from the right of the wall axis (the outside of an outer wall)"),
            ("mark", "Mark"),
            ("element", "Element"),
            ("size", "Size, mm"),
            ("qty", "Qty"),
            ("note", "Note"),
            ("sleeve", "Sleeve"),
            ("round", "Round opening"),
            ("rect", "Rectangular opening"),
            ("door", "Door opening"),
            ("window", "Window opening"),
            ("opening", "Opening"),
            ("length", "length"),
            ("thickness", "thickness"),
            ("systems", "Systems: "),
            ("n1", "Dimensions in millimetres."),
            ("n2", "Horizontal: from the start of the wall axis; vertical: from the floor of the storey."),
            ("n3", "Round openings and sleeves: to the centre."),
            ("n4", "Sleeves are set before concreting; the opening is the outside diameter of the sleeve."),
            ("ps", "S"),
            ("po", "O"),
        ],
    }
}

struct Words(&'static [(&'static str, &'static str)]);

impl Words {
    fn get(&self, key: &str) -> &'static str {
        self.0.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or("")
    }
}

/// A number of millimetres as written on the sheet: whole, or with one decimal.
fn n(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.1}")
    }
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// What a mark stands for.
#[derive(Clone, Debug)]
struct Kind {
    /// sorting: sleeves first, then round openings, then rectangles; then by size
    order: (u8, i64, i64),
    sleeve: bool,
    element: String,
    size: String,
}

/// The key of the mark of a row of `penetration_table`, and what it stands for.
fn kind_of(r: &Value, w: &Words) -> Option<(String, Kind)> {
    if let Some(od) = f(&r["sleeve_od_mm"]) {
        let wall = f(&r["sleeve_wall_mm"]).unwrap_or(0.0);
        let len = f(&r["sleeve_length_mm"]).unwrap_or(0.0);
        let mat = r["sleeve_material"].as_str().unwrap_or("");
        let set = r["sleeve_set_name"].as_str().or_else(|| r["sleeve_material_name"].as_str()).unwrap_or(mat);
        let key = format!("S|{}|{}|{}|{}", n(od), n(wall), n(len), mat);
        let k = Kind {
            order: (0, (od * 10.0) as i64, len as i64),
            sleeve: true,
            element: format!("{}: {}", w.get("sleeve"), set),
            size: format!("Ø{}×{}, L={}", n(od), n(wall), n(len)),
        };
        return Some((key, k));
    }
    match r["shape"].as_str() {
        Some("circle") => {
            let d = f(&r["d_mm"])?;
            Some((format!("R|{}", n(d)), Kind { order: (1, d as i64, 0), sleeve: false, element: w.get("round").into(), size: format!("Ø{}", n(d)) }))
        }
        _ => {
            let (a, b) = (f(&r["w_mm"])?, f(&r["h_mm"])?);
            Some((
                format!("Q|{}|{}", n(a), n(b)),
                Kind { order: (2, a as i64, b as i64), sleeve: false, element: w.get("rect").into(), size: format!("{}×{}", n(a), n(b)) },
            ))
        }
    }
}

struct Sheet {
    doc: CadDocument,
}

impl Sheet {
    fn add(&mut self, ty: &str, layer: &str, geom: Value) -> Option<acadrust::types::Handle> {
        let (h, _) = crate::draw_ops::add(&mut self.doc, &json!({"type": ty, "layer": layer, "geom": geom})).ok()?;
        crate::draw_ops::parse_handle(&h).ok()
    }

    fn line(&mut self, layer: &str, a: (f64, f64), b: (f64, f64)) {
        if (a.0 - b.0).abs() + (a.1 - b.1).abs() > 1e-6 {
            self.add("LINE", layer, json!({"start": [a.0, a.1], "end": [b.0, b.1]}));
        }
    }

    fn rect(&mut self, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.add("LWPOLYLINE", layer, json!({"pts": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "closed": true}));
    }

    fn circle(&mut self, layer: &str, c: (f64, f64), r: f64) {
        if r > 0.0 {
            self.add("CIRCLE", layer, json!({"center": [c.0, c.1], "radius": r}));
        }
    }

    fn text(&mut self, layer: &str, at: (f64, f64), h: f64, s: &str) {
        if !s.is_empty() {
            self.add("TEXT", layer, json!({"at": [at.0, at.1], "height": h, "text": s}));
        }
    }

    /// A dimension of the sheet's style: `kind` horizontal or vertical, the line `off` from the points.
    fn dim(&mut self, kind: &str, a: (f64, f64), b: (f64, f64), off: f64) {
        let along = if kind == "horizontal" { (a.0 - b.0).abs() } else { (a.1 - b.1).abs() };
        if along < 0.5 {
            return;
        }
        let Some(h) = self.add("DIMENSION", "DIM", json!({"kind": kind, "p1": [a.0, a.1], "p2": [b.0, b.1], "offset": off})) else { return };
        if let Some(EntityType::Dimension(d)) = self.doc.get_entity_mut(h) {
            d.base_mut().style_name = STYLE.into();
        }
    }
}

const STYLE: &str = "SKT_SHEET";
const TEXT_H: f64 = 70.0;

/// The style of text and dimensions: Tahoma, and dimensions in whole millimetres with text of `TEXT_H`.
fn styles(doc: &mut CadDocument) {
    let current = doc.header.current_text_style_handle;
    for st in doc.text_styles.iter_mut() {
        if st.name.eq_ignore_ascii_case("Standard") {
            st.font_file = "tahoma.ttf".into();
            st.true_type_font = "Tahoma".into();
        }
    }
    let mut ds = DimStyle::new(STYLE);
    ds.handle = doc.allocate_handle();
    ds.dimtxsty_handle = current;
    ds.dimtxt = TEXT_H;
    ds.dimasz = 50.0;
    ds.dimexo = 30.0;
    ds.dimexe = 40.0;
    ds.dimgap = 20.0;
    ds.dimscale = 1.0;
    ds.dimdec = 0;
    ds.dimzin = 8;
    let _ = doc.dim_styles.add(ds);
    for (name, aci) in [("A-WALL", 7), ("A-OPEN", 4), ("MEP-OPEN", 1), ("MEP-SLEEVE", 3), ("DIM", 8), ("TEXT", 7), ("TABLE", 7)] {
        let _ = crate::draw_ops::add_layer(doc, &json!({"name": name, "aci": aci}));
    }
}

/// The drawing of `data` (`wall_elevations`): the DXF text and the marks of the whole drawing.
pub fn dxf(data: &Value, lang: &str, title: &str) -> Result<(String, Value), String> {
    let w = Words(words(lang));
    let walls = data["walls"].as_array().cloned().unwrap_or_default();
    // the marks of the drawing
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    for wall in &walls {
        for r in wall["runs"].as_array().into_iter().flatten() {
            if let Some((k, kind)) = kind_of(r, &w) {
                kinds.entry(k).or_insert(kind);
            }
        }
    }
    let mut ordered: Vec<(String, Kind)> = kinds.into_iter().collect();
    ordered.sort_by(|a, b| a.1.order.cmp(&b.1.order).then(a.0.cmp(&b.0)));
    let (mut ns, mut no) = (0, 0);
    let marks: Vec<(String, String, Kind)> = ordered
        .into_iter()
        .map(|(k, kind)| {
            let m = if kind.sleeve {
                ns += 1;
                format!("{}{ns}", w.get("ps"))
            } else {
                no += 1;
                format!("{}{no}", w.get("po"))
            };
            (k, m, kind)
        })
        .collect();
    let mark_of = |r: &Value| -> Option<&(String, String, Kind)> {
        let (k, _) = kind_of(r, &w)?;
        marks.iter().find(|x| x.0 == k)
    };

    let mut doc = crate::draw_ops::new_document(&json!({"units": "mm"})).map_err(|e| e.1)?;
    styles(&mut doc);
    let mut s = Sheet { doc };
    let mut top = 0.0;
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    for wall in &walls {
        let (x0, x1) = (f(&wall["x0"]).unwrap_or(0.0), f(&wall["x1"]).unwrap_or(0.0));
        let (z0, z1) = (f(&wall["z0"]).unwrap_or(0.0), f(&wall["z1"]).unwrap_or(0.0));
        // this sheet: its top at `top`, the elevation under the title
        let dy = top - 900.0 - z1;
        let p = |x: f64, z: f64| (x, z + dy);
        // title
        let name = wall["name"].as_str().unwrap_or("");
        let head = if title.is_empty() { format!("{} {name}", w.get("title")) } else { format!("{title} — {} {name}", w.get("title")) };
        s.text("TEXT", p(x0, z1 + 650.0), 150.0, head.trim());
        let line2 = format!(
            "{} · {} {} · {} {} · {}",
            wall["storey"].as_str().unwrap_or(""),
            w.get("length"),
            n(f(&wall["length"]).unwrap_or(x1 - x0)),
            w.get("thickness"),
            n(f(&wall["thickness"]).unwrap_or(0.0)),
            wall["guid"].as_str().unwrap_or("")
        );
        s.text("TEXT", p(x0, z1 + 450.0), 80.0, &line2);
        s.text("TEXT", p(x0, z1 + 280.0), TEXT_H, w.get("view"));
        // the wall
        let (a, b) = (p(x0, z0), p(x1, z1));
        s.rect("A-WALL", a.0, a.1, b.0, b.1);
        s.dim("horizontal", p(x0, z0), p(x1, z0), -1050.0);
        s.dim("vertical", p(x0, z0), p(x0, z1), -350.0);
        // doors, windows and other openings of the wall
        let mut edges: Vec<f64> = Vec::new();
        let mut table_rows: Vec<(String, String, String, usize, String)> = Vec::new();
        let mut door_sizes: BTreeMap<(String, String), usize> = BTreeMap::new();
        for o in wall["openings"].as_array().into_iter().flatten() {
            let (ox0, ox1, oz0, oz1) = (f(&o["x0"]).unwrap_or(0.0), f(&o["x1"]).unwrap_or(0.0), f(&o["z0"]).unwrap_or(0.0), f(&o["z1"]).unwrap_or(0.0));
            let (a, b) = (p(ox0, oz0), p(ox1, oz1));
            s.rect("A-OPEN", a.0, a.1, b.0, b.1);
            s.line("A-OPEN", a, b);
            s.line("A-OPEN", (a.0, b.1), (b.0, a.1));
            let what = match o["kind"].as_str() {
                Some("door") => w.get("door"),
                Some("window") => w.get("window"),
                _ => w.get("opening"),
            };
            let size = format!("{}×{}", n(ox1 - ox0), n(oz1 - oz0));
            // the words inside the opening: on one line when they fit, else the size under the kind
            let one = format!("{what} {size}");
            if crate::font::text_width(&one, TEXT_H) + 80.0 <= ox1 - ox0 {
                s.text("TEXT", p(ox0 + 40.0, oz1 - 40.0 - TEXT_H), TEXT_H, &one);
            } else {
                s.text("TEXT", p(ox0 + 40.0, oz1 - 40.0 - TEXT_H), TEXT_H, what);
                s.text("TEXT", p(ox0 + 40.0, oz1 - 80.0 - 2.0 * TEXT_H), TEXT_H, &size);
            }
            *door_sizes.entry((what.to_string(), size)).or_default() += 1;
            edges.push(ox0);
            edges.push(ox1);
            // from the floor: the sill (when it is above the floor) and the head
            let mut ys = vec![0.0];
            if oz0.abs() > 0.5 {
                ys.push(oz0);
            }
            ys.push(oz1);
            for pair in ys.windows(2) {
                s.dim("vertical", p(ox0, pair[0]), p(ox0, pair[1]), -150.0);
            }
        }
        // the openings of runs
        let mut centres: Vec<f64> = Vec::new();
        let mut here: BTreeMap<String, usize> = BTreeMap::new();
        let mut systems_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for r in wall["runs"].as_array().into_iter().flatten() {
            let (Some(x), Some(z)) = (f(&r["offset_mm"]), f(&r["axis_z_mm"])) else { continue };
            let c = p(x, z);
            let mark = mark_of(r);
            let half = match r["shape"].as_str() {
                Some("circle") => {
                    let d = f(&r["d_mm"]).unwrap_or(0.0);
                    s.circle("MEP-OPEN", c, d / 2.0);
                    if let (Some(od), Some(wl)) = (f(&r["sleeve_od_mm"]), f(&r["sleeve_wall_mm"])) {
                        s.circle("MEP-SLEEVE", c, od / 2.0 - wl);
                    } else {
                        let k = d / 2.0 * std::f64::consts::FRAC_1_SQRT_2;
                        s.line("MEP-OPEN", (c.0 - k, c.1 - k), (c.0 + k, c.1 + k));
                        s.line("MEP-OPEN", (c.0 - k, c.1 + k), (c.0 + k, c.1 - k));
                    }
                    (d / 2.0, d / 2.0)
                }
                _ => {
                    let (ww, hh) = (f(&r["w_mm"]).unwrap_or(0.0), f(&r["h_mm"]).unwrap_or(0.0));
                    let (a, b) = ((c.0 - ww / 2.0, c.1 - hh / 2.0), (c.0 + ww / 2.0, c.1 + hh / 2.0));
                    s.rect("MEP-OPEN", a.0, a.1, b.0, b.1);
                    s.line("MEP-OPEN", a, b);
                    s.line("MEP-OPEN", (a.0, b.1), (b.0, a.1));
                    (ww / 2.0, hh / 2.0)
                }
            };
            if let Some((_, m, _)) = mark {
                s.text("TEXT", (c.0 + half.0 + 30.0, c.1 + half.1 + 10.0), TEXT_H, m);
                *here.entry(m.clone()).or_default() += 1;
                *totals.entry(m.clone()).or_default() += 1;
                let names = systems_of.entry(m.clone()).or_default();
                for sys in r["systems"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                    if !names.iter().any(|x| x == sys) {
                        names.push(sys.to_string());
                    }
                }
            }
            centres.push(x);
            // from the floor to the centre, to the left of the opening (its mark is to the right)
            s.dim("vertical", p(x, 0.0), p(x, z), -(half.0 + 120.0));
        }
        // the rows of dimensions under the wall: centres of the openings of runs, then the edges of doors and windows
        for (row, mut xs) in [(350.0, centres), (700.0, edges)] {
            if xs.is_empty() {
                continue;
            }
            xs.push(x0);
            xs.push(x1);
            xs.sort_by(|a, b| a.total_cmp(b));
            xs.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            for pair in xs.windows(2) {
                s.dim("horizontal", p(pair[0], z0), p(pair[1], z0), -row);
            }
        }
        // the table of this wall
        for (k, m, kind) in &marks {
            let _ = k;
            if let Some(q) = here.get(m) {
                let sys = systems_of.get(m).map(|v| v.join(", ")).unwrap_or_default();
                let note = if sys.is_empty() { String::new() } else { format!("{}{sys}", w.get("systems")) };
                table_rows.push((m.clone(), kind.element.clone(), kind.size.clone(), *q, note));
            }
        }
        for ((what, size), q) in door_sizes {
            table_rows.push(("—".into(), what, size, q, String::new()));
        }
        let widths = [350.0, 2600.0, 1500.0, 400.0, 2600.0];
        let tx = x1 + 1000.0;
        let ty = z1;
        let row_h = 220.0;
        let head = [w.get("mark"), w.get("element"), w.get("size"), w.get("qty"), w.get("note")];
        let rows = table_rows.len() + 1;
        let total_w: f64 = widths.iter().sum();
        let mut y = ty;
        for i in 0..=rows {
            s.line("TABLE", p(tx, y), p(tx + total_w, y));
            if i < rows {
                y -= row_h;
            }
        }
        let mut x = tx;
        for wd in widths.iter().copied().chain(std::iter::once(0.0)) {
            s.line("TABLE", p(x, ty), p(x, ty - row_h * rows as f64));
            x += wd;
        }
        let cell = |s: &mut Sheet, row: usize, col: usize, text: &str| {
            let cx = tx + widths[..col].iter().sum::<f64>() + 40.0;
            let cy = ty - row_h * (row as f64 + 1.0) + 75.0;
            s.text("TABLE", p(cx, cy), TEXT_H, text);
        };
        for (c, h) in head.iter().enumerate() {
            cell(&mut s, 0, c, h);
        }
        for (i, (m, e, sz, q, note)) in table_rows.iter().enumerate() {
            cell(&mut s, i + 1, 0, m);
            cell(&mut s, i + 1, 1, e);
            cell(&mut s, i + 1, 2, sz);
            cell(&mut s, i + 1, 3, &q.to_string());
            cell(&mut s, i + 1, 4, note);
        }
        // notes under the table
        let mut ny = ty - row_h * rows as f64 - 200.0;
        for key in ["n1", "n2", "n3", "n4"] {
            s.text("TEXT", p(tx, ny), 60.0, w.get(key));
            ny -= 120.0;
        }
        let bottom = (z0 - 1300.0).min(ny - 100.0);
        top = bottom + dy - 1500.0;
    }
    // a CAD program draws a dimension from its block: each gets one
    crate::dim_build::add_blocks(&mut s.doc);
    crate::assign_missing_handles(&mut s.doc);
    let bytes = DxfWriter::new(&s.doc).write_to_vec().map_err(|e| format!("dxf write: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("dxf is not UTF-8: {e}"))?;
    let list: Vec<Value> = marks
        .iter()
        .map(|(_, m, k)| json!({"mark": m, "sleeve": k.sleeve, "element": k.element, "size": k.size, "count": totals.get(m).copied().unwrap_or(0)}))
        .collect();
    Ok((text, json!(list)))
}
