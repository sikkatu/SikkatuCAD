// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What is cast into the concrete to fasten something to it: plates with anchors, and bolts. They stand on the drawings of the
//! elements and on those of the formwork with their marks; a list says how many there are and where each of them goes, from
//! the axes and by its height. A plate has a drawing of its own: an assembly drawing of a building product with its
//! designation (ГОСТ 21.501-2018, 7.1 and 7.2.3: the designation of the set, the letter И and the mark), attached to the set.
//! A bolt is bought by its standard and has none.

use std::collections::BTreeMap;

use serde_json::{json, Value as J};

use super::form::tongue;
use super::pen::{Sheet, AXES, FLOOR, MARKS, WALL};
use super::place::{add, grow, len, sub, Taken, NOTHING, P2};
use super::steel::diameter;
use super::table::{Cell, Table};
use crate::plan_sheet::level_text;

/// How a plate is made, millimetres and kilograms.
pub(crate) struct Made {
    pub plate: [f64; 3],
    pub places: Vec<P2>,
    pub d: f64,
    pub long: f64,
    /// The plates at the ends of the anchors: side and thickness.
    pub end: Option<P2>,
    /// The steel of the plate and that of the anchors.
    pub steel: [String; 2],
    /// The standard that the steel of the anchors is sold by.
    pub by: String,
    /// The plate, an anchor, the plate at its end.
    pub masses: [f64; 3],
}

/// Parts that are alike.
pub(crate) struct Kind {
    pub mark: String,
    pub bolt: bool,
    /// Nothing for what another program has made.
    pub made: Option<Made>,
    pub name: String,
    /// What a bolt is bought by: its name and its standard.
    pub standard: Option<[String; 2]>,
    pub count: usize,
    pub mass: f64,
}

/// One of them, where it is.
pub(crate) struct Spot {
    pub kind: usize,
    pub guid: String,
    /// The element that it is in: its mark or its name.
    pub host: String,
    /// `top`, `bottom` or `side`.
    pub side: &'static str,
    /// From an axis to its middle, across and up the plan, millimetres; no name: from the edge of the element.
    pub from: [(String, f64); 2],
    /// The height of its middle, metres.
    pub level: f64,
}

#[derive(Default)]
pub(crate) struct Embeds {
    pub kinds: Vec<Kind>,
    pub spots: Vec<Spot>,
}

/// One of them on a view, millimetres.
#[derive(Clone)]
pub(crate) struct Cast {
    pub mark: String,
    /// Which one of the model it is.
    pub guid: String,
    /// Its number in the list, where the view tells it.
    pub no: Option<usize>,
    /// The plate, or the round of a bolt.
    pub shape: Vec<P2>,
    /// Its anchors where they are seen from their side.
    pub lines: Vec<(P2, P2)>,
    /// It is at the face that is looked at, or stands at a side.
    pub seen: bool,
}

impl Cast {
    pub fn middle(&self) -> P2 {
        let mut b = NOTHING;
        self.shape.iter().for_each(|p| grow(&mut b, *p));
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    }
}

const WORDS: &[(&str, [&str; 5])] = &[
    ("title", ["Embedded parts", "Закладные изделия", "预埋件", "Piezas ahogadas", "แผ่นเหล็กฝัง"]),
    ("where", ["Where the embedded parts are", "Привязка закладных изделий", "预埋件定位表", "Ubicación de las piezas ahogadas", "ตำแหน่งแผ่นเหล็กฝัง"]),
    ("one", ["Embedded part {m}", "Изделие закладное {m}", "预埋件 {m}", "Pieza ahogada {m}", "แผ่นเหล็กฝัง {m}"]),
    ("bolt", ["Bolt {m}", "Болт {m}", "地脚螺栓 {m}", "Ancla {m}", "สลักเกลียว {m}"]),
    ("mark", ["Mark", "Марка", "代号", "Marca", "เครื่องหมาย"]),
    ("standard", ["Standard", "Обозначение", "标准", "Norma", "มาตรฐาน"]),
    ("name", ["Name", "Наименование", "名称", "Nombre", "รายการ"]),
    ("count", ["Count", "Кол.", "数量", "Cant.", "จำนวน"]),
    ("each", ["One, kg", "Масса ед., кг", "单重，千克", "Unidad, kg", "ต่อชิ้น กก."]),
    ("sum", ["All, kg", "Всего, кг", "合计，千克", "Total, kg", "รวม กก."]),
    ("all", ["Together", "Итого", "总计", "Total", "รวม"]),
    ("no", ["No.", "№", "序号", "N.º", "ลำดับ"]),
    ("host", ["Element", "Элемент", "构件", "Elemento", "ชิ้นส่วน"]),
    ("face", ["Face", "Грань", "表面", "Cara", "ผิว"]),
    ("across", ["Across, from an axis, mm", "По горизонтали, от оси, мм", "水平方向，距轴线，毫米", "Horizontal, desde un eje, mm", "แนวนอน จากแนวแกน มม."]),
    ("up", ["Up the plan, from an axis, mm", "По вертикали плана, от оси, мм", "竖直方向，距轴线，毫米", "Vertical en planta, desde un eje, mm", "แนวตั้งบนแปลน จากแนวแกน มม."]),
    ("level", ["Level", "Отметка", "标高", "Nivel", "ระดับ"]),
    ("top", ["top", "верх", "顶面", "arriba", "บน"]),
    ("bottom", ["bottom", "низ", "底面", "abajo", "ล่าง"]),
    ("side", ["side", "бок", "侧面", "lado", "ข้าง"]),
    ("edge", ["from the edge", "от края", "距边缘", "desde el borde", "จากขอบ"]),
    ("where_says", ["The middle of the plate or the axis of the bolt is told; its level is that of the middle on a side, of the face of the concrete on top and at the bottom.", "Даны середина пластины или ось болта. Отметка на боковой грани – середина пластины, сверху и снизу – поверхность бетона.", "尺寸为钢板中心或螺栓轴线；侧面标高为钢板中心，顶面和底面标高为混凝土表面。", "Se da el centro de la placa o el eje del ancla. El nivel es el del centro en un lado, y el de la superficie del concreto arriba y abajo.", "ระบุกึ่งกลางแผ่นหรือแกนสลักเกลียว ระดับบนผิวข้างคือกึ่งกลางแผ่น ด้านบนและล่างคือผิวคอนกรีต"]),
    ("flush", ["The plates are flush with the concrete. Fix them to the formwork and check their places before the concrete is poured.", "Пластины заподлицо с бетоном. Закрепить на опалубке до бетонирования и проверить привязку до укладки бетона.", "钢板与混凝土表面齐平。浇筑前固定在模板上并复核位置。", "Las placas quedan al ras del concreto. Se fijan a la cimbra antes de colar y se revisa su lugar.", "แผ่นเหล็กเสมอผิวคอนกรีต ยึดกับแบบหล่อและตรวจตำแหน่งก่อนเทคอนกรีต"]),
    ("aside", ["Bars are not cut for the anchors: they go aside.", "Арматуру под анкеры не резать: стержни отодвигать.", "不得为锚筋切断钢筋，钢筋应避让。", "Las varillas no se cortan por las anclas: se hacen a un lado.", "ห้ามตัดเหล็กเสริมเพื่อใส่เหล็กยึด: ให้ขยับเหล็กหลบ"]),
    ("pos", ["Pos.", "Поз.", "编号", "Pos.", "เบอร์"]),
    ("spec", ["Specification", "Спецификация", "明细表", "Especificación", "รายการวัสดุ"]),
    ("note", ["Note", "Примечание", "备注", "Nota", "หมายเหตุ"]),
    ("notes", ["Notes", "Примечания", "说明", "Notas", "หมายเหตุ"]),
    ("weld", ["The anchors are welded to the plates end on by GOST 14098-2014, without a hook.", "Анкеры приварить к пластинам в тавр по ГОСТ 14098-2014.", "锚筋与钢板采用 T 形焊接（GOST 14098-2014）。", "Las anclas se sueldan a tope en T a las placas según GOST 14098-2014.", "เชื่อมเหล็กยึดกับแผ่นแบบตัว T ตาม GOST 14098-2014 ไม่มีตะขอ"]),
    ("make", ["Pieces of this mark: {n}. All of them together {kg} kg.", "Изготовить {n} шт., общая масса {kg} кг.", "制作 {n} 件，总质量 {kg} 千克。", "Fabricar {n} pzas; masa total {kg} kg.", "ทำ {n} ชิ้น น้ำหนักรวม {kg} กก."]),
    ("unproved", ["What the part carries has not been reckoned: its sizes are those that the rules for its making ask for.", "Несущая способность изделия не считалась: размеры приняты по конструктивным требованиям.", "未计算预埋件承载力：尺寸按构造要求确定。", "La capacidad de la pieza no se ha calculado: sus medidas siguen los requisitos constructivos.", "ไม่ได้คำนวณกำลังของแผ่นเหล็กฝัง: ขนาดเป็นไปตามข้อกำหนดการผลิต"]),
    ("behind", ["From the side of the anchors", "Вид со стороны анкеров", "锚筋侧视图", "Vista del lado de las anclas", "มองจากด้านเหล็กยึด"]),
    ("no_in", ["In brackets beside the marks of embedded parts: their numbers in the list of them.", "В скобках у марок закладных изделий – номера строк в таблице их привязки.", "预埋件代号后括号内为定位表序号。", "Entre paréntesis junto a las marcas de las piezas ahogadas, su número en la tabla de ubicación.", "ในวงเล็บข้างเครื่องหมายแผ่นเหล็กฝังคือลำดับในตารางตำแหน่ง"]),
];

pub(crate) fn word(lang: &str, key: &str) -> &'static str {
    let i = crate::sheet::form::TONGUES.iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

fn decimal(x: f64, digits: usize, lang: &str) -> String {
    let s = format!("{x:.digits$}");
    if tongue(lang) == "ru" { s.replace('.', ",") } else { s }
}

impl Embeds {
    /// The standards that the drawings of the parts name.
    pub fn standards(&self) -> Vec<&str> {
        let drawn: Vec<&Made> = self.kinds.iter().filter(|k| k.drawn()).filter_map(|k| k.made.as_ref()).collect();
        let mut out: Vec<&str> = drawn.iter().map(|m| m.by.as_str()).filter(|s| !s.is_empty()).collect();
        if !drawn.is_empty() {
            out.extend(["ГОСТ 14098-2014", SHEET]);
        }
        out.extend(self.kinds.iter().filter_map(|k| Some(k.standard.as_ref()?[1].as_str())));
        out
    }
}

impl Kind {
    /// Whether it has a drawing of its own.
    pub fn drawn(&self) -> bool {
        self.made.is_some() && !self.bolt
    }

    /// What it is called in a specification, and what it is made or bought by. `code`: the designation of the set.
    pub fn named(&self, code: &str, lang: &str) -> [String; 2] {
        match &self.standard {
            Some([name, by]) => [by.clone(), word(lang, "bolt").replace("{m}", name)],
            None if self.drawn() => [self.designation(code), word(lang, "one").replace("{m}", &self.mark)],
            None => [String::new(), self.name.clone()],
        }
    }

    /// ГОСТ 21.501-2018, 7.2.3: `845-5-КЖ.И-МН1`.
    pub fn designation(&self, code: &str) -> String {
        if code.is_empty() { self.mark.clone() } else { format!("{code}.И-{}", self.mark) }
    }
}

/// The kinds as the schedule of the bars has them, for the specifications and the table of the steel.
pub(crate) fn told(e: &Embeds, code: &str, lang: &str) -> J {
    json!(e.kinds.iter().map(|k| {
        let [by, name] = k.named(code, lang);
        let steel: Vec<J> = steel(k).into_iter().map(|((flat, steel, size), kg)| json!({"flat": flat, "steel": steel, "size": size as f64 / 10.0, "mass": kg})).collect();
        json!({"mark": k.mark, "by": by, "name": name, "count": k.count, "mass_each": k.mass, "mass": k.mass * k.count as f64, "steel": steel})
    }).collect::<Vec<_>>())
}

/// The list of all of them, and where each one goes.
pub(crate) fn tables(e: &Embeds, code: &str, lang: &str) -> Vec<Table<'static>> {
    let kg = |x: f64, digits: usize| Cell::Middle(decimal(x, digits, lang));
    let mut rows: Vec<Vec<Cell>> = e.kinds.iter().map(|k| {
        let [by, name] = k.named(code, lang);
        vec![Cell::Middle(k.mark.clone()), Cell::Left(by), Cell::Left(name), Cell::Middle(k.count.to_string()), kg(k.mass, 2), kg(k.mass * k.count as f64, 1)]
    }).collect();
    let empty = || Cell::Left(String::new());
    rows.push(vec![empty(), empty(), Cell::Left(word(lang, "all").into()), Cell::Middle(e.kinds.iter().map(|k| k.count).sum::<usize>().to_string()), empty(), kg(e.kinds.iter().map(|k| k.mass * k.count as f64).sum(), 1)]);
    let head = [("mark", 16.0), ("standard", 46.0), ("name", 74.0), ("count", 12.0), ("each", 18.0), ("sum", 18.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    let mut out = vec![Table::plain(word(lang, "title"), &head, 12.0, 7.0, rows)];
    let at = |(tag, far): &(String, f64)| {
        let n = format!("{:.0}", far.abs());
        Cell::Middle(if tag.is_empty() { format!("{n} {}", word(lang, "edge")) } else if far.abs() < 0.5 { tag.clone() } else { format!("{tag} {} {n}", if *far < 0.0 { "−" } else { "+" }) })
    };
    let rows = e.spots.iter().enumerate().map(|(i, s)| {
        vec![Cell::Middle((i + 1).to_string()), Cell::Middle(e.kinds[s.kind].mark.clone()), Cell::Left(s.host.clone()), Cell::Middle(word(lang, s.side).into()), at(&s.from[0]), at(&s.from[1]), Cell::Middle(level_text((s.level * 1000.0).round() / 1000.0, lang))]
    }).collect();
    let head = [("no", 10.0), ("mark", 16.0), ("host", 30.0), ("face", 16.0), ("across", 38.0), ("up", 38.0), ("level", 22.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    out.push(Table::plain(word(lang, "where"), &head, 14.0, 6.0, rows));
    let notes = ["where_says", "flush", "aside"].iter().enumerate().map(|(i, k)| format!("{} {}", i + 1, word(lang, k))).collect();
    out.push(Table::notes(word(lang, "notes"), 120.0, notes));
    out
}

/// So near to one another parts that are alike are told by one mark, millimetres.
const TOGETHER: f64 = 620.0;

/// Draws the parts on a view with their marks. Those alike that stand together have one mark with their number.
pub(crate) fn draw(s: &mut Sheet, taken: &mut Taken, all: &[Cast]) {
    let k = s.k;
    let whole = s.of.take();
    for c in all {
        s.of = Some(c.guid.clone());
        let n = c.shape.len();
        for i in 0..n {
            let (p, q) = (c.shape[i], c.shape[(i + 1) % n]);
            if c.seen { s.line_of(WALL, p, q, 35) } else { s.dashed(WALL, p, q) }
        }
        taken.shape(&vec![c.shape.clone()]);
        for (p, q) in &c.lines {
            s.dashed(FLOOR, *p, *q);
            taken.lines.push((*p, *q));
        }
    }
    s.of = whole;
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, c) in all.iter().enumerate() {
        let near = |g: &Vec<usize>| g.iter().any(|j| all[*j].mark == c.mark && all[*j].seen == c.seen && len(sub(all[*j].middle(), c.middle())) < TOGETHER);
        // one that stands between two groups joins them
        let mut mine = vec![i];
        let mut i = 0;
        while i < groups.len() {
            if near(&groups[i]) { mine.extend(groups.remove(i)) } else { i += 1 }
        }
        mine.sort_unstable();
        groups.push(mine);
    }
    groups.sort();
    for g in groups {
        let first = &all[g[0]];
        let mut t = if g.len() > 1 { format!("{} {}", g.len(), first.mark) } else { first.mark.clone() };
        let mut nos: Vec<usize> = g.iter().filter_map(|i| all[*i].no).collect();
        nos.sort_unstable();
        if let (Some(a), Some(b)) = (nos.first(), nos.last()) {
            let whole = b - a + 1 == nos.len();
            let list = if a == b { a.to_string() } else if whole { format!("{a}–{b}") } else { nos.iter().map(usize::to_string).collect::<Vec<_>>().join(", ") };
            t = format!("{t} ({list})");
        }
        let cap = 2.5 * k;
        let spots: Vec<P2> = g.iter().map(|i| all[*i].middle()).collect();
        match taken.led_from(&spots, crate::font::text_width(&t, cap), cap, 0.0, k) {
            Some((path, mid)) => {
                s.line(MARKS, path[0], path[1]);
                s.line(MARKS, path[1], path[2]);
                s.text(MARKS, mid, cap, &t, true);
            }
            None => taken.crowd += 20,
        }
    }
}

// ------------------------------------------------------------------------------------------- the drawing of a plate

/// Scales that a plate is drawn at, the largest first (GOST 2.302-68).
pub(crate) const SCALES: &[f64] = &[2.0, 2.5, 4.0, 5.0, 10.0, 15.0, 20.0];

/// A plate from its side and from the side of its anchors, with its sizes; its origin is the middle of its face.
pub(crate) fn part(s: &mut Sheet, m: &Made, lang: &str) {
    let k = s.k;
    let [a, b, t] = m.plate;
    let mut taken = Taken::default();
    let deep = t + m.long + m.end.map_or(0.0, |e| e[1]);
    let boxed = |s: &mut Sheet, b: [f64; 4]| s.outline(WALL, &[[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]);
    let alone = |i: usize| { let mut v: Vec<f64> = m.places.iter().map(|p| p[i]).collect(); v.sort_by(f64::total_cmp); v.dedup_by(|x, y| (*x - *y).abs() < 0.5); v };
    let (xs, ys) = (alone(0), alone(1));
    // ---- from the side: the face up, the anchors down
    boxed(s, [-a / 2.0, -t, a / 2.0, 0.0]);
    taken.shape(&vec![vec![[-a / 2.0, -t], [a / 2.0, -t], [a / 2.0, 0.0], [-a / 2.0, 0.0]]]);
    for x in &xs {
        boxed(s, [x - m.d / 2.0, -t - m.long, x + m.d / 2.0, -t]);
        taken.lines.push(([*x, -t], [*x, -deep]));
        if let Some([w, _]) = m.end {
            boxed(s, [x - w / 2.0, -deep, x + w / 2.0, -t - m.long]);
        }
        crate::plan_sheet::axis_line(s, [*x, 3.0 * k], [*x, -deep - 3.0 * k]);
    }
    let edge = -a / 2.0 - 9.0 * k;
    let mut at = vec![(-t, 0.0, None), (-t - m.long, -t, None)];
    if m.end.is_some() {
        at.push((-deep, -t - m.long, None));
    }
    at.reverse();
    let up = super::steel::lifts(&at, k).unwrap_or(1) as f64;
    super::steel::numbers(s, false, &at, -a / 2.0, edge - 3.2 * k * up);
    s.dim(false, -deep, 0.0, edge - 3.2 * k * up, edge - (8.0 + 6.4 * up) * k, 0, 0.0);
    taken.words.push([edge - (13.0 + 6.4 * up) * k, -deep, -a / 2.0, 0.0]);
    // ---- the anchors from behind, under it
    let low = -deep - 16.0 * k - b / 2.0;
    boxed(s, [-a / 2.0, low - b / 2.0, a / 2.0, low + b / 2.0]);
    taken.shape(&vec![vec![[-a / 2.0, low - b / 2.0], [a / 2.0, low - b / 2.0], [a / 2.0, low + b / 2.0], [-a / 2.0, low + b / 2.0]]]);
    s.text(MARKS, [-a / 2.0, low + b / 2.0 + 3.0 * k], 3.5 * k, word(lang, "behind"), false);
    taken.words.push([-a / 2.0, low + b / 2.0 + 2.0 * k, -a / 2.0 + crate::font::text_width(word(lang, "behind"), 3.5 * k), low + b / 2.0 + 7.0 * k]);
    for [x, y] in &m.places {
        let c = [*x, low + y];
        if let Some([w, _]) = m.end {
            let q = [[-w, -w], [w, -w], [w, w], [-w, w]].map(|p| add(c, [p[0] / 2.0, p[1] / 2.0]));
            s.outline(WALL, &q);
            (0..12).for_each(|i| { let at = |j: i32| { let (sn, cs) = crate::exact::sin_cos(f64::from(j) * std::f64::consts::PI / 6.0); add(c, [m.d / 2.0 * cs, m.d / 2.0 * sn]) }; if i % 2 == 0 { s.line(FLOOR, at(i), at(i + 1)) } });
        } else {
            s.circle(WALL, c, m.d / 2.0);
        }
        let r = m.end.map_or(m.d, |e| e[0]) / 2.0 + 2.0 * k;
        s.line(AXES, [c[0] - r, c[1]], [c[0] + r, c[1]]);
        s.line(AXES, [c[0], c[1] - r], [c[0], c[1] + r]);
    }
    for (level, half, v, from) in [(true, a / 2.0, &xs, low - b / 2.0), (false, b / 2.0, &ys, -a / 2.0)] {
        let mid = if level { 0.0 } else { low };
        let stops: Vec<f64> = std::iter::once(-half).chain(v.iter().copied()).chain([half]).map(|x| x + mid).collect();
        let all: Vec<(f64, f64, Option<String>)> = stops.windows(2).map(|w| (w[0], w[1], None)).collect();
        let up = super::steel::lifts(&all, k).unwrap_or(1) as f64;
        let line = from - (9.0 + 3.2 * up) * k;
        super::steel::numbers(s, level, &all, from, line);
        s.dim(level, mid - half, mid + half, line, line - (8.0 + if level { 0.0 } else { 3.2 * up }) * k, 0, 0.0);
    }
    s.takes([-a / 2.0 - 26.0 * k, low]);
    // ---- the positions, at the right
    let mut say = |t: &str, at: P2, y: f64| {
        let x = a / 2.0 + 12.0 * k;
        s.line(MARKS, at, [x, y]);
        s.line(MARKS, [x, y], [x + 7.0 * k, y]);
        s.text(MARKS, [x + 3.5 * k, y + 2.4 * k], 3.5 * k, t, true);
    };
    let last = xs.last().copied().unwrap_or(0.0);
    say("1", [a / 2.0 - 4.0 * k.min(a / 20.0), -t / 2.0], 7.0 * k);
    say("2", [last, -t - m.long * 0.5], -t - m.long * 0.5 + 2.0 * k);
    if let Some([w, e]) = m.end {
        say("3", [last + w * 0.35, -deep + e / 2.0], (-deep + e / 2.0).min(-t - m.long * 0.5 - 8.0 * k));
    }
}

const SHEET: &str = "ГОСТ 19903-2015";

/// What a plate is made of and how.
pub(crate) fn sheet(k: &Kind, m: &Made, lang: &str) -> Vec<Table<'static>> {
    let n = m.places.len();
    let flat = |a: f64, b: f64, t: f64, steel: &str| format!("−{a:.0}×{b:.0}×{t:.0}, {steel}");
    let kg = |x: f64| Cell::Middle(decimal(x, 2, lang));
    let empty = || Cell::Left(String::new());
    let mut rows = vec![
        vec![Cell::Middle("1".into()), Cell::Left(SHEET.into()), Cell::Left(flat(m.plate[0], m.plate[1], m.plate[2], &m.steel[0])), Cell::Middle("1".into()), kg(m.masses[0]), empty()],
        vec![Cell::Middle("2".into()), Cell::Left(m.by.clone()), Cell::Left(format!("{} {}, L={:.0}", diameter(m.d, tongue(lang)), m.steel[1], m.long)), Cell::Middle(n.to_string()), kg(m.masses[1]), empty()],
    ];
    if let Some([w, t]) = m.end {
        rows.push(vec![Cell::Middle("3".into()), Cell::Left(SHEET.into()), Cell::Left(flat(w, w, t, &m.steel[0])), Cell::Middle(n.to_string()), kg(m.masses[2]), empty()]);
    }
    let head = [("pos", 12.0), ("standard", 42.0), ("name", 58.0), ("count", 12.0), ("each", 18.0), ("note", 28.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    let notes = [word(lang, "weld").to_string(), word(lang, "make").replace("{n}", &k.count.to_string()).replace("{kg}", &decimal(k.mass * k.count as f64, 1, lang)), word(lang, "unproved").into()];
    vec![
        Table::plain(word(lang, "spec"), &head, 12.0, 7.0, rows),
        Table::notes(word(lang, "notes"), 170.0, notes.into_iter().enumerate().map(|(i, t)| format!("{} {t}", i + 1)).collect()),
    ]
}

/// Steel by its class and size, kilograms: that of the anchors by diameter, that of the plates by thickness (`true`). Bolts are
/// bought whole (ГОСТ 21.501-2018, А.10).
pub(crate) fn steel(k: &Kind) -> BTreeMap<(bool, String, i64), f64> {
    let mut out = BTreeMap::new();
    if let Some(m) = k.made.as_ref().filter(|_| !k.bolt) {
        let n = m.places.len() as f64;
        let mut put = |flat: bool, steel: &str, size: f64, kg: f64| *out.entry((flat, steel.to_string(), (size * 10.0).round() as i64)).or_insert(0.0) += kg;
        put(false, &m.steel[1], m.d, m.masses[1] * n);
        put(true, &m.steel[0], m.plate[2], m.masses[0]);
        if let Some(e) = m.end {
            put(true, &m.steel[0], e[1], m.masses[2] * n);
        }
    }
    out
}
