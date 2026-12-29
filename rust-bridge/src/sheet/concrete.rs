// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The working drawings of reinforced concrete: which elements stand on which sheet, at what scale, with the specification of
//! their bars beside them (ГОСТ 21.501-2018, 6.4 and 6.5). A sheet has one scale; elements of one kind share it as long as they
//! go on it.

use serde_json::{json, Value as J};

use super::form::{tongue, Paper};
use super::pen::{Sheet, MARKS};
use super::place::{grow, Box4, Corner, Free, NOTHING, P2};
use super::steel::{self, diameter, Piece, What};
use super::table::{flow, Cell, Put, Table, BESIDE, OVER};

/// What a view takes over itself for its name.
const NAME: f64 = 9.0;
/// Between the views of an element.
const APART: f64 = 6.0;

const WORDS: &[(&str, [&str; 5])] = &[
    ("pile", ["Piles", "Сваи", "桩", "Pilotes", "เสาเข็ม"]),
    ("footing", ["Footings", "Фундаменты", "基础", "Zapatas", "ฐานราก"]),
    ("raft", ["Foundation slab", "Фундаментная плита", "筏板", "Losa de cimentación", "แผ่นฐานราก"]),
    ("grade", ["Grade beams", "Фундаментные балки", "基础梁", "Contratrabes", "คานคอดิน"]),
    ("column", ["Columns", "Колонны", "柱", "Columnas", "เสา"]),
    ("wall", ["Walls", "Стены", "墙", "Muros", "ผนัง"]),
    ("beam", ["Beams", "Балки", "梁", "Trabes", "คาน"]),
    ("member", ["Beams", "Балки", "梁", "Trabes", "คาน"]),
    ("slab", ["Slabs", "Плиты", "板", "Losas", "แผ่นพื้น"]),
    ("roof", ["Roof slabs", "Плиты покрытия", "屋面板", "Losas de azotea", "แผ่นหลังคา"]),
    ("stair", ["Stairs", "Лестницы", "楼梯", "Escaleras", "บันได"]),
    ("lower", ["Lower bars", "Нижняя арматура", "下部钢筋", "Varillas inferiores", "เหล็กล่าง"]),
    ("upper", ["Upper bars", "Верхняя арматура", "上部钢筋", "Varillas superiores", "เหล็กบน"]),
    ("near", ["Bars at the near face", "Арматура у ближней грани", "近侧钢筋", "Varillas en la cara cercana", "เหล็กผิวใกล้"]),
    ("far", ["Bars at the far face", "Арматура у дальней грани", "远侧钢筋", "Varillas en la cara lejana", "เหล็กผิวไกล"]),
    ("pieces", ["pcs", "шт.", "件", "pzas", "ชิ้น"]),
    ("mirrored", ["{n} of them mirrored", "из них зеркально {n}", "其中镜像 {n}", "{n} de ellas en espejo", "กลับด้าน {n}"]),
    ("spec", ["Specification", "Спецификация", "明细表", "Especificación", "รายการวัสดุ"]),
    ("pos", ["Pos.", "Поз.", "编号", "Pos.", "เบอร์"]),
    ("standard", ["Standard", "Обозначение", "标准", "Norma", "มาตรฐาน"]),
    ("name", ["Name", "Наименование", "名称", "Nombre", "รายการ"]),
    ("count", ["Count", "Кол.", "数量", "Cant.", "จำนวน"]),
    ("each", ["One, kg", "Масса ед., кг", "单重，千克", "Unidad, kg", "ต่อชิ้น กก."]),
    ("note", ["Note", "Примечание", "备注", "Nota", "หมายเหตุ"]),
    ("concrete", ["Concrete", "Бетон", "混凝土", "Concreto", "คอนกรีต"]),
    ("notes", ["Notes", "Примечания", "说明", "Notas", "หมายเหตุ"]),
    ("cover", ["Concrete over the bars: {c}.", "Защитный слой бетона, от грани до стержня: {c}.", "混凝土保护层（至钢筋表面）：{c}。", "Recubrimiento, de la cara a la varilla: {c}.", "ระยะหุ้มจากผิวถึงเหล็ก: {c}"]),
    ("ties", ["stirrups {n} mm", "хомуты {n} мм", "箍筋 {n} 毫米", "estribos {n} mm", "เหล็กปลอก {n} มม."]),
    ("bars", ["bars {n} mm", "стержни {n} мм", "钢筋 {n} 毫米", "varillas {n} mm", "เหล็กเส้น {n} มม."]),
    ("below", ["from below {n} mm", "снизу {n} мм", "底部 {n} 毫米", "abajo {n} mm", "ด้านล่าง {n} มม."]),
    ("above", ["from above {n} mm", "сверху {n} мм", "顶部 {n} 毫米", "arriba {n} mm", "ด้านบน {n} มม."]),
    ("laps", ["Bars are joined by laps, without welding: {c}.", "Стержни соединяются внахлёстку, без сварки: {c}.", "钢筋采用搭接连接，不焊接：{c}。", "Las varillas se unen con traslapes, sin soldadura: {c}.", "ต่อเหล็กด้วยการทาบ ไม่เชื่อม: {c}"]),
    ("mark", ["Mark", "Марка", "代号", "Marca", "เครื่องหมาย"]),
    ("layout_spec", ["Elements of the layout", "Спецификация к схеме расположения", "构件表", "Elementos de la planta", "รายการชิ้นส่วนในผัง"]),
    ("sheet_no", ["sheet {n}", "лист {n}", "第 {n} 张", "hoja {n}", "แผ่น {n}"]),
    ("no_bars", ["without bars", "без арматуры", "无钢筋", "sin varillas", "ไม่มีเหล็กเสริม"]),
    ("low_says", ["Under the marks of what is in the ground stands the height of its lower face.", "Под марками фундаментов и свай дана отметка низа.", "基础和桩的代号下方为底面标高。", "Bajo las marcas de la cimentación está el nivel de su cara inferior.", "ใต้เครื่องหมายฐานรากและเสาเข็มคือระดับผิวล่าง"]),
    ("high_says", ["Under the marks of the slabs stands the height of their upper face.", "Под марками плит дана отметка верха.", "板的代号下方为板面标高。", "Bajo las marcas de las losas está el nivel de su cara superior.", "ใต้เครื่องหมายแผ่นพื้นคือระดับผิวบน"]),
    ("no_axes", ["The model has no axes: the dimensions are between the middles of the elements.", "В модели нет координационных осей: размеры даны между серединами элементов.", "模型中无轴线：尺寸为构件中心间距。", "El modelo no tiene ejes: las dimensiones van entre los centros de los elementos.", "โมเดลไม่มีแนวแกน: ระยะวัดระหว่างกึ่งกลางชิ้นส่วน"]),
    ("sizes", ["Stirrups are measured between their inner faces, other bars over the outer ones.", "Размеры хомутов даны по внутренним граням, других стержней по наружным.", "箍筋尺寸为内皮尺寸，其他钢筋为外皮尺寸。", "Los estribos se miden por dentro, las demás varillas por fuera.", "ขนาดเหล็กปลอกวัดจากผิวใน เหล็กอื่นวัดจากผิวนอก"]),
];

/// The kinds for a sheet with one mark on it.
const ONES: &[(&str, &str)] = &[
    ("Piles", "Pile"), ("Footings", "Footing"), ("Grade beams", "Grade beam"), ("Columns", "Column"), ("Walls", "Wall"), ("Beams", "Beam"), ("Slabs", "Slab"), ("Roof slabs", "Roof slab"),
    ("Сваи", "Свая"), ("Фундаменты", "Фундамент"), ("Фундаментные балки", "Фундаментная балка"), ("Колонны", "Колонна"), ("Стены", "Стена"), ("Балки", "Балка"), ("Плиты", "Плита"), ("Плиты покрытия", "Плита покрытия"), ("Лестницы", "Лестница"),
    ("Pilotes", "Pilote"), ("Zapatas", "Zapata"), ("Contratrabes", "Contratrabe"), ("Columnas", "Columna"), ("Muros", "Muro"), ("Trabes", "Trabe"), ("Losas", "Losa"), ("Losas de azotea", "Losa de azotea"), ("Escaleras", "Escalera"),
];

/// `one_…`: a kind as the name of one element.
pub(crate) fn word(lang: &str, key: &str) -> &'static str {
    if let Some(kind) = key.strip_prefix("one_") {
        let many = word(lang, kind);
        return ONES.iter().find(|w| w.0 == many).map_or(many, |w| w.1);
    }
    let i = crate::sheet::form::TONGUES.iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

fn decimal(x: f64, digits: usize, lang: &str) -> String {
    let s = format!("{x:.digits$}");
    if tongue(lang) == "ru" { s.replace('.', ",") } else { s }
}

/// Papers and scales for a kind, the first ones first.
fn tries(kind: &str) -> &'static [(&'static str, f64)] {
    match kind {
        "slab" | "roof" | "raft" => &[("A3", 50.0), ("A2", 50.0), ("A3", 75.0), ("A2", 75.0), ("A1", 50.0), ("A2", 100.0), ("A1", 75.0), ("A1", 100.0), ("A0", 100.0), ("A1", 200.0), ("A0", 200.0)],
        "wall" => &[("A3", 25.0), ("A2", 25.0), ("A3", 50.0), ("A2", 50.0), ("A1", 25.0), ("A1", 50.0), ("A2", 75.0), ("A1", 100.0), ("A0", 100.0), ("A0", 200.0)],
        _ => &[("A3", 20.0), ("A3", 25.0), ("A2", 20.0), ("A2", 25.0), ("A3", 50.0), ("A2", 50.0), ("A1", 25.0), ("A1", 50.0), ("A0", 50.0), ("A1", 100.0), ("A0", 100.0)],
    }
}

/// Views that stay together on one sheet: an element, or one of the two plans of a slab.
pub(crate) struct Part {
    pub piece: usize,
    pub views: Vec<usize>,
}

pub(crate) fn parts(pieces: &[Piece]) -> Vec<Part> {
    let mut out = Vec::new();
    for (i, p) in pieces.iter().enumerate().filter(|x| !x.1.idle) {
        // the plans of a slab may stand on two sheets, and so may the faces of a wall
        if p.views.iter().any(|v| matches!(v.what, What::Lower | What::Upper)) {
            out.extend((0..p.views.len()).map(|v| Part { piece: i, views: vec![v] }));
        } else {
            out.push(Part { piece: i, views: (0..p.views.len()).collect() });
        }
    }
    out
}

/// A sheet that is planned.
pub(crate) struct Page {
    pub paper: Paper,
    pub k: f64,
    pub name: String,
    pub parts: Vec<usize>,
    /// Which view of which part has its origin where, and where its name begins.
    pub at: Vec<(usize, usize, P2, P2)>,
    /// Parts of its tables: the specification and the notes.
    pub tables: Vec<(usize, Put)>,
}

/// So many lines through the words of an element are no harm.
const FEW: usize = 8;
/// Paper wider than this is taken only when nothing goes on a smaller one, millimetres.
const ROOMY: f64 = 900.0;
/// While a view is measured nobody knows the numbers of its sections yet.
const WIDEST: usize = 88;

/// How large the views are at a scale, millimetres of the paper from their origins.
#[derive(Default)]
struct Sizes(std::collections::HashMap<(usize, usize, i64), (Box4, usize)>);

impl Sizes {
    /// The box, and how crowded it is.
    fn of(&mut self, pieces: &[Piece], part: &Part, view: usize, k: f64, lang: &str) -> Result<(Box4, usize), String> {
        let key = (part.piece, view, k as i64);
        if let Some(b) = self.0.get(&key) {
            return Ok(*b);
        }
        let mut crowd = 0;
        let b = Sheet::measured(k, |s| crowd = steel::draw(s, &pieces[part.piece].views[view], lang, WIDEST))?;
        let b = (b.map(|x| x / k), crowd);
        self.0.insert(key, b);
        Ok(b)
    }
}

/// The views of a part beside one another: how large they are together, and where the upper left corner of the box of each is in
/// it. The first one is the largest; its sections stand at its right, or under it when it is long.
fn together(boxes: &[Box4]) -> (P2, Vec<P2>) {
    let size = |b: &Box4| [b[2] - b[0], b[3] - b[1] + NAME];
    let one = size(&boxes[0]);
    let rest: Vec<P2> = boxes[1..].iter().map(size).collect();
    let mut at = vec![[0.0, 0.0]];
    if rest.is_empty() {
        return (one, at);
    }
    if one[0] > 1.3 * one[1] {
        let mut x = 0.0;
        for r in &rest {
            at.push([x, one[1] + APART]);
            x += r[0] + APART;
        }
        let high = rest.iter().map(|r| r[1]).fold(0.0, f64::max);
        ([one[0].max(x - APART), one[1] + APART + high], at)
    } else {
        let mut y = 0.0;
        for r in &rest {
            at.push([one[0] + APART, y]);
            y += r[1] + APART;
        }
        let wide = rest.iter().map(|r| r[0]).fold(0.0, f64::max);
        ([one[0] + APART + wide, one[1].max(y - APART)], at)
    }
}

/// The sheets of the elements. `free`: the free part of a paper.
pub(crate) fn pages(pieces: &[Piece], parts: &[Part], schedule: &J, lang: &str, asked: (Option<Paper>, Option<f64>), free: &dyn Fn(&Paper) -> Free) -> Result<Vec<Page>, String> {
    let mut sizes = Sizes::default();
    let mut out: Vec<Page> = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let kind = pieces[parts[i].piece].kind;
        let mut all: Vec<(Paper, f64)> = tries(kind).iter().filter_map(|t| Some((Paper::of(t.0)?, t.1))).collect();
        if let (_, Some(k)) = asked {
            all = ["A3", "A2", "A1", "A0"].iter().filter_map(|n| Some((Paper::of(n)?, k))).collect();
        }
        if let Some(p) = &asked.0 {
            let mut scales: Vec<f64> = all.iter().map(|t| t.1).collect();
            scales.sort_by(f64::total_cmp);
            scales.dedup();
            all = scales.into_iter().map(|k| (p.clone(), k)).collect();
        }
        // the first paper and scale it goes on where nothing is written over lines, else the one with the fewest of them
        let mut found: Option<(usize, Page, bool)> = None;
        for with in [true, false] {
            for (paper, k) in &all {
                if found.is_some() && paper.size[0] > ROOMY {
                    break;
                }
                let Some(p) = page(pieces, parts, &[i], paper, *k, schedule, lang, free, &mut sizes, with)? else { continue };
                let mut crowd = 0;
                for v in &parts[i].views {
                    crowd += sizes.of(pieces, &parts[i], *v, *k, lang)?.1;
                }
                if found.as_ref().is_none_or(|f| crowd < f.0) {
                    found = Some((crowd, p, with));
                }
                if crowd <= FEW {
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let Some((_, mut best, with)) = found else {
            return Err(pieces[parts[i].piece].mark.clone());
        };
        // as many as go on that paper, or on a larger one when more of them share it than it is larger
        let mut n = 1;
        if with {
            let mut full = |paper: &Paper, k: f64| -> Result<Option<(Page, usize)>, String> {
                let mut out: Option<(Page, usize)> = None;
                while let Some(p) = parts.get(i + out.as_ref().map_or(0, |o| o.1)).filter(|p| pieces[p.piece].kind == kind) {
                    let n = out.as_ref().map_or(1, |o| o.1 + 1);
                    let _ = p;
                    let more: Vec<usize> = (i..i + n).collect();
                    match page(pieces, parts, &more, paper, k, schedule, lang, free, &mut sizes, true)? {
                        Some(p) => out = Some((p, n)),
                        None => break,
                    }
                }
                Ok(out)
            };
            let area = |p: &Paper| p.size[0] * p.size[1];
            let (first, k) = (best.paper.clone(), best.k);
            for paper in std::iter::once(&first).chain(all.iter().map(|t| &t.0).filter(|p| area(p) > area(&first) && p.size[0] <= ROOMY)) {
                if let Some((p, m)) = full(paper, k)? {
                    if m as f64 / area(paper) > 1.05 * n as f64 / area(&best.paper) || m > n && paper.name == best.paper.name {
                        (best, n) = (p, m);
                    }
                }
            }
        }
        i += n;
        best.name = called(pieces, parts, &best.parts, lang);
        out.push(best);
    }
    Ok(out)
}

/// The name of a sheet: the kind and the marks, for a slab which of its bars.
fn called(pieces: &[Piece], parts: &[Part], of: &[usize], lang: &str) -> String {
    let p = |i: usize| &pieces[parts[i].piece];
    let mut marks: Vec<&str> = of.iter().map(|i| p(*i).mark.as_str()).collect();
    marks.dedup();
    let marks = if marks.len() > 3 { format!("{} – {}", marks[0], marks[marks.len() - 1]) } else { marks.join(", ") };
    let one = of.iter().all(|i| parts[*i].piece == parts[of[0]].piece);
    let kind = word(lang, p(of[0]).kind);
    let mut name = format!("{} {marks}", if one { word(lang, &format!("one_{}", p(of[0]).kind)) } else { kind });
    let mut plans: Vec<&str> = of.iter().filter_map(|i| layer(&p(*i).views[parts[*i].views[0]].what)).collect();
    plans.dedup();
    if let [one] = plans[..] {
        if matches!(p(of[0]).views[parts[of[0]].views[0]].what, What::Lower | What::Upper) {
            name = format!("{name}. {}", word(lang, one));
        }
    }
    name
}

fn layer(w: &What) -> Option<&'static str> {
    match w { What::Lower => Some("lower"), What::Upper => Some("upper"), What::Near => Some("near"), What::Far => Some("far"), _ => None }
}

#[allow(clippy::too_many_arguments)]
fn page(pieces: &[Piece], parts: &[Part], of: &[usize], paper: &Paper, k: f64, schedule: &J, lang: &str, free: &dyn Fn(&Paper) -> Free, sizes: &mut Sizes, with: bool) -> Result<Option<Page>, String> {
    let page = free(paper);
    let mut boxes = Vec::new();
    for i in of {
        let list: Vec<Box4> = parts[*i].views.iter().map(|v| sizes.of(pieces, &parts[*i], *v, k, lang).map(|x| x.0)).collect::<Result<_, _>>()?;
        boxes.push((*i, together(&list), list));
    }
    let tables = if with { tables(pieces, parts, of, schedule, lang) } else { Vec::new() };
    let whole = |free: &mut Free| -> Option<Vec<(usize, Put)>> {
        let mut put = Vec::new();
        for (n, t) in tables.iter().enumerate() {
            let (w, h) = (t.wide(), t.whole() + OVER);
            let c = free.corner(w, h, Corner::RightTop)?;
            free.take(&[c[0] - BESIDE, c[1] - h - BESIDE, c[0] + w, c[1]]);
            put.push((n, Put { page: 0, table: n, at: [c[0], c[1] - OVER], rows: 0..t.rows.len(), part: 0 }));
        }
        Some(put)
    };
    let views = |free: &mut Free| -> Option<Vec<(usize, usize, P2, P2)>> {
        let mut at = Vec::new();
        for (i, (size, places), list) in &boxes {
            let c = free.corner(size[0], size[1], Corner::LeftTop)?;
            free.take(&[c[0] - BESIDE, c[1] - size[1] - BESIDE, c[0] + size[0] + BESIDE, c[1]]);
            for ((v, p), b) in parts[*i].views.iter().zip(places).zip(list) {
                let left = [c[0] + p[0], c[1] - p[1]];
                at.push((*i, *v, [left[0] - b[0], left[1] - NAME - b[3]], [left[0], left[1] - 5.0]));
            }
        }
        Some(at)
    };
    let mut a = page.clone();
    let mut done = whole(&mut a).and_then(|put| Some((views(&mut a)?, put)));
    if done.is_none() {
        let mut b = page.clone();
        done = views(&mut b).and_then(|at| {
            let mut c = b.clone();
            if let Some(put) = whole(&mut c) {
                return Some((at, put));
            }
            let put = flow(&tables, &b).filter(|p| p.iter().all(|x| x.page == 0))?;
            Some((at, put.into_iter().map(|p| (p.table, p)).collect()))
        });
    }
    Ok(done.map(|(at, tables)| Page { paper: paper.clone(), k, name: String::new(), parts: of.to_vec(), at, tables }))
}

/// The specification of the elements on a sheet and what has to be said of them. The bars of an element stand on one sheet
/// only: that of its first view.
pub(crate) fn tables(pieces: &[Piece], parts: &[Part], of: &[usize], schedule: &J, lang: &str) -> Vec<Table<'static>> {
    let first = |i: usize| parts.iter().position(|p| p.piece == parts[i].piece) == Some(i);
    let mine: Vec<&Piece> = of.iter().filter(|i| first(**i)).map(|i| &pieces[parts[*i].piece]).collect();
    let mut out = Vec::new();
    if !mine.is_empty() {
        out.push(spec(&mine, schedule, lang));
    }
    let mut all: Vec<&Piece> = Vec::new();
    for i in of {
        let p = &pieces[parts[*i].piece];
        if !all.iter().any(|o| o.mark == p.mark) {
            all.push(p);
        }
    }
    out.push(Table::notes(word(lang, "notes"), 120.0, notes(&all, lang)));
    out
}

fn list(v: &J) -> &[J] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// How many of an element there are, behind its mark.
fn many(p: &Piece, lang: &str) -> String {
    match (p.count, p.mirrored) {
        (0 | 1, _) => String::new(),
        (n, 0) => format!(" ({n} {})", word(lang, "pieces")),
        (n, k) => format!(" ({n} {}, {})", word(lang, "pieces"), word(lang, "mirrored").replace("{n}", &k.to_string())),
    }
}

/// Form 7 of ГОСТ Р 21.101-2026: a heading for each mark, its bars, its concrete.
fn spec(pieces: &[&Piece], schedule: &J, lang: &str) -> Table<'static> {
    let empty = || Cell::Left(String::new());
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    for p in pieces {
        rows.push(vec![empty(), empty(), Cell::Under(format!("{} ({} {})", p.mark, p.count, word(lang, "pieces"))), empty(), empty(), empty()]);
        for (mark, n) in &p.positions {
            let Some(b) = list(&schedule["positions"]).iter().find(|b| b["mark"] == mark.as_str()) else { continue };
            let grade = b["grade"].as_str().unwrap_or("");
            let standard = list(&schedule["steel"]).iter().find(|k| k["steel"] == b["grade"]).and_then(|k| k["standard"].as_str()).unwrap_or("");
            let size = diameter(b["diameter"].as_f64().unwrap_or(0.0) * 1000.0, lang);
            rows.push(vec![
                Cell::Middle(mark.clone()), Cell::Left(standard.into()), Cell::Left(format!("{size} {grade}, L={:.0}", b["length"].as_f64().unwrap_or(0.0) * 1000.0).replace(" ,", ",")),
                Cell::Middle(n.to_string()), Cell::Middle(decimal(b["mass_each"].as_f64().unwrap_or(0.0), 2, lang)), empty(),
            ]);
        }
        for (kind, n) in &p.embeds {
            let e = &schedule["embeds"][*kind];
            rows.push(vec![
                Cell::Middle(e["mark"].as_str().unwrap_or("").into()), Cell::Left(e["by"].as_str().unwrap_or("").into()), Cell::Left(e["name"].as_str().unwrap_or("").into()),
                Cell::Middle(n.to_string()), Cell::Middle(decimal(e["mass_each"].as_f64().unwrap_or(0.0), 2, lang)), empty(),
            ]);
        }
        let concrete = p.concrete.as_deref().map(|c| if tongue(lang) == "ru" { c.replacen('B', "В", 1) } else { c.into() }).unwrap_or_default();
        rows.push(vec![empty(), empty(), Cell::Left(format!("{} {concrete}", word(lang, "concrete")).trim_end().into()), Cell::Middle(decimal(p.volume, 2, lang)), empty(), Cell::Middle(if tongue(lang) == "ru" { "м³" } else { "m³" }.into())]);
    }
    let head = [("pos", 12.0), ("standard", 36.0), ("name", 46.0), ("count", 12.0), ("each", 16.0), ("note", 24.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    Table::plain(word(lang, "spec"), &head, 12.0, 6.0, rows)
}

/// What the views do not say: the concrete over the bars and the laps, those that are the same for all elements once.
fn notes(pieces: &[&Piece], lang: &str) -> Vec<String> {
    let mut by: Vec<(String, String, Vec<&str>)> = Vec::new();
    let mut say = |kind: &str, what: String, mark: &'_ str| {
        // the marks live as long as the pieces
        let mark: &str = pieces.iter().find(|p| p.mark == mark).map_or("", |p| p.mark.as_str());
        match by.iter_mut().find(|b| b.0 == kind && b.1 == what) {
            Some(b) => b.2.push(mark),
            None => by.push((kind.into(), what, vec![mark])),
        }
    };
    for p in pieces {
        let mut parts: Vec<String> = Vec::new();
        let least = |ties: bool, of: &dyn Fn(&What) -> bool| p.views.iter().filter(|v| of(&v.what)).flat_map(|v| v.cover.iter().filter(move |c| c.0 == ties)).map(|c| c.1).fold(f64::INFINITY, f64::min);
        let mut add = |key: &str, n: f64| if n.is_finite() { parts.push(word(lang, key).replace("{n}", &format!("{n:.0}"))) };
        if p.views.iter().any(|v| matches!(v.what, What::Lower | What::Upper)) {
            add("below", least(false, &|w| *w == What::Lower));
            add("above", least(false, &|w| *w == What::Upper));
        } else {
            add("ties", least(true, &|_| true));
            add("bars", least(false, &|_| true));
        }
        if !parts.is_empty() {
            say("cover", parts.join(", "), &p.mark);
        }
        if !p.laps.is_empty() {
            say("laps", p.laps.iter().map(|(d, l)| format!("{} – {l:.0} мм", diameter(*d, lang))).map(|t| if tongue(lang) == "ru" { t } else { t.replace("мм", "mm") }).collect::<Vec<_>>().join(", "), &p.mark);
        }
    }
    let all = pieces.len();
    let mut out: Vec<String> = by.iter().map(|(kind, what, marks)| {
        let t = word(lang, kind).replace("{c}", what);
        if marks.len() == all { t } else { format!("{}: {t}", marks.join(", ")) }
    }).collect();
    out.push(word(lang, "sizes").into());
    out.into_iter().enumerate().map(|(i, t)| format!("{} {t}", i + 1)).collect()
}

/// Draws the views of a page with their names. Where each of them lies, for the memory of the sheet.
pub(crate) fn draw(s: &mut Sheet, pieces: &[Piece], parts: &[Part], page: &Page, lang: &str) -> J {
    let mut lie: Vec<J> = Vec::new();
    // the sections are numbered through on a sheet
    let sections = |i: usize| parts[i].views.iter().filter(|v| matches!(pieces[parts[i].piece].views[**v].what, What::Section(_))).count();
    for (i, v, at, name) in &page.at {
        let piece = &pieces[parts[*i].piece];
        let first = 1 + page.parts.iter().take_while(|p| *p != i).map(|p| sections(*p)).sum::<usize>();
        let view = &piece.views[*v];
        s.of = piece.guids.first().cloned();
        s.shift = [at[0] * page.k, at[1] * page.k];
        let whole = std::mem::replace(&mut s.frame, NOTHING);
        steel::draw(s, view, lang, first);
        s.of = None;
        let title = match view.what {
            What::Section(n) => format!("{0}–{0}", first + n),
            What::Along(n, thick) => {
                let count = many(piece, lang);
                format!("{}{}{count}, h={thick}", piece.mark, if n > 0 { format!("–{n}") } else { String::new() })
            }
            w => {
                let count = many(piece, lang);
                format!("{}{count}{}", piece.mark, layer(&w).map(|l| format!(". {}", word(lang, l))).unwrap_or_default())
            }
        };
        s.on_paper([0.0, 0.0], |s| s.text(MARKS, *name, 3.5, &title, false));
        lie.push(json!({"of": format!("{}:{v}", piece.guids.first().map_or("", String::as_str)), "view": s.frame, "shift": s.shift}));
        let b = s.frame;
        s.frame = whole;
        [[b[0], b[1]], [b[2], b[3]]].into_iter().for_each(|p| grow(&mut s.frame, p));
    }
    json!(lie)
}

/// The steel of the marks in the form of the schedule: what `bar_sheet` makes its table of.
pub(crate) fn by_marks(pieces: &[Piece], schedule: &J) -> J {
    let of = |mark: &str| list(&schedule["positions"]).iter().find(|b| b["mark"] == mark);
    let elements: Vec<J> = pieces.iter().filter(|p| !p.idle).map(|p| {
        let mut by: Vec<(J, J, f64)> = Vec::new();
        for (mark, n) in &p.positions {
            let Some(b) = of(mark) else { continue };
            let kg = b["mass_each"].as_f64().unwrap_or(0.0) * *n as f64;
            match by.iter_mut().find(|x| x.0 == b["grade"] && x.1 == b["diameter"]) {
                Some(x) => x.2 += kg,
                None => by.push((b["grade"].clone(), b["diameter"].clone(), kg)),
            }
        }
        let mass: f64 = by.iter().map(|x| x.2).sum();
        let embeds: Vec<J> = p.embeds.iter().map(|(k, n)| json!({"mark": schedule["embeds"][*k]["mark"], "count": n})).collect();
        json!({"embeds": embeds, "names": [p.mark], "count": p.count, "by": by.iter().map(|x| json!({"steel": x.0, "diameter": x.1, "mass": x.2})).collect::<Vec<_>>(), "mass": mass})
    }).collect();
    let mut out = schedule.clone();
    out["elements"] = json!(elements);
    out
}
