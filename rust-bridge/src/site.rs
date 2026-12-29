// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `site`: what those who tie the bars of an element do one after the other, and what is looked at before the concrete comes.
//! `ifc_doc/ifc_site.rs` finds the numbers in the model; here they become steps and checks in the words of a language. How far a
//! bar may lie from its place is that of SP 70.13330.2012, table 5.10. How much the element carries when a mistake is made is
//! what SIKKATU says in its file of results, and nothing here works it out.
//!
//! The answers to the checks are notes beside the model (`notes.rs`) with a label, so that a photograph and a voice go with them.

use serde_json::{json, Value as J};

use crate::notes::Answer;
use crate::refusal::Refusal;
use crate::results::Mistake;
use crate::sheet::concrete;
use crate::sheet::form::tongue;
use crate::view::ApiErr;

/// Stirrups at one step from one place to another, millimetres.
#[derive(Clone, Debug, Default)]
pub(crate) struct Zone {
    pub from: f64,
    pub to: f64,
    /// The step of most of them, and the least and the largest where some have stepped aside.
    pub step: f64,
    pub of: Option<(f64, f64)>,
    pub n: usize,
}

/// Bars of one position in a step, millimetres.
#[derive(Clone, Debug, Default)]
pub(crate) struct Row {
    pub mark: String,
    pub diameter: f64,
    pub steel: String,
    pub length: f64,
    pub count: usize,
    /// The step that most of them lie at.
    pub step: Option<f64>,
    /// The least and the largest step where some lie at another one.
    pub steps: Option<(f64, f64)>,
    pub guids: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Step {
    pub what: &'static str,
    /// Which way the bars lie, or how the stirrups come to their places.
    pub way: Option<&'static str>,
    pub rows: Vec<Row>,
    /// Where stirrups stand along the element.
    pub zones: Vec<Zone>,
    pub count: usize,
    /// Two where the same goes to both faces of a wall.
    pub faces: usize,
    pub high: Option<f64>,
    /// The end of a beam that the places of its stirrups are measured from, in the model.
    pub zero: Option<[f64; 3]>,
    /// What the step is about and is no bar of the element: starters from below, embedded parts.
    pub more: Vec<String>,
}

/// Bars that stand out of the concrete: how many of a diameter, how far, and how deep they are in it at least.
#[derive(Clone, Debug, Default)]
pub(crate) struct Out {
    pub diameter: f64,
    pub count: usize,
    pub least: f64,
    pub most: f64,
    pub deep: f64,
    pub guids: Vec<String>,
}

/// An element that is tied at once: one body, or beams of one line, or slabs that are poured together.
#[derive(Clone, Debug, Default)]
pub(crate) struct Elem {
    pub mark: String,
    /// The mark that the model gives it, where others with the same mark have other bars.
    pub same_mark: Option<String>,
    pub kind: &'static str,
    /// What it is called where its kind does not say it: `parapet`, `ground`.
    pub called: Option<&'static str>,
    pub names: Vec<String>,
    pub guids: Vec<String>,
    pub bars: Vec<String>,
    pub storey: Option<String>,
    pub concrete: Option<String>,
    pub volume: f64,
    pub size: Vec<f64>,
    /// How thick the plate of a stair is under its treads.
    pub plate: Option<f64>,
    pub count: usize,
    pub mass: f64,
    pub steps: Vec<Step>,
    /// The concrete over the bars: `below`, `above`, over the `ties` or over the `bars`.
    pub cover: Vec<(&'static str, f64)>,
    pub laps: Vec<(f64, f64)>,
    pub chairs: usize,
    pub chair_high: Option<f64>,
    pub spacers: usize,
    pub knots: usize,
    pub embeds: Vec<(String, usize)>,
    pub embed_guids: Vec<String>,
    /// The least and the largest corner of the concrete and the bars, metres.
    pub cube: [[f64; 3]; 2],
    /// What comes up into it from below, and what stands out of it.
    pub below: Vec<Out>,
    pub out: Vec<Out>,
}

/// What is tied in a model, in the words of a language: the elements in the order that they are built, and the bars that lie in
/// none of them.
#[derive(Debug)]
pub(crate) struct Site {
    pub lang: &'static str,
    pub elems: Vec<Elem>,
    pub loose: Vec<String>,
}

/// What the calculation says of a mistake at a place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Danger {
    pub mistake: String,
    pub carries: f64,
    /// It is among those that the house does not forgive.
    pub watch: bool,
    /// Of a net every second bar of a way is meant, of a beam one bar.
    pub net: bool,
}

/// The place of an answer among the checks.
pub(crate) const LABEL: &str = "site-check:";

const WORDS: &[(&str, [&str; 5])] = &[
    // ---- the steps
    ("forms", ["Formwork and spacers", "Опалубка и фиксаторы", "模板与垫块", "Cimbra y separadores", "แบบหล่อและลูกปูน"]),
    ("forms_do", ["The formwork stands firm, is clean and oiled. Set the spacers: {n} pcs{c}.", "Опалубка стоит крепко, внутри чисто, доски смазаны. Расставьте фиксаторы: {n} шт.{c}.", "模板牢固、干净并已涂脱模剂。放置垫块：{n} 个{c}。", "La cimbra está firme, limpia y con desmoldante. Coloque los separadores: {n} pzas{c}.", "แบบหล่อมั่นคง สะอาด และทาน้ำมันแล้ว วางลูกปูน {n} ลูก{c}"]),
    ("lower", ["Lower net, {w}", "Нижняя сетка, {w}", "下层网，{w}", "Malla inferior, {w}", "ตะแกรงล่าง {w}"]),
    ("lower_do", ["Mark the places with chalk and lay the bars on the spacers.", "Разметьте места мелом и разложите стержни на фиксаторы.", "用粉笔标出位置，把钢筋放在垫块上。", "Marque los lugares con gis y tienda las varillas sobre los separadores.", "ทำเครื่องหมายตำแหน่งด้วยชอล์กแล้ววางเหล็กบนลูกปูน"]),
    ("upper", ["Upper net, {w}", "Верхняя сетка, {w}", "上层网，{w}", "Malla superior, {w}", "ตะแกรงบน {w}"]),
    ("upper_do", ["Lay the bars on the chairs at their marks.", "Разложите стержни на подставки по меткам.", "按标记把钢筋放在马凳上。", "Tienda las varillas sobre las silletas según las marcas.", "วางเหล็กบนตีนกาตามเครื่องหมาย"]),
    ("then_do", ["Lay them across the bars before and tie them with wire where they cross.", "Положите поперёк предыдущих и свяжите проволокой на пересечениях.", "横放在前一层钢筋上，交叉处用铁丝绑扎。", "Colóquelas a través de las anteriores y amárrelas con alambre en los cruces.", "วางขวางเหล็กชุดก่อนแล้วผูกด้วยลวดตรงที่ตัดกัน"]),
    ("long", ["along the long side", "вдоль длинной стороны", "沿长边", "a lo largo del lado largo", "ตามด้านยาว"]),
    ("short", ["along the short side", "вдоль короткой стороны", "沿短边", "a lo largo del lado corto", "ตามด้านสั้น"]),
    ("one", ["one way", "в одну сторону", "一个方向", "en un sentido", "ทิศทางหนึ่ง"]),
    ("other", ["the other way", "в другую сторону", "另一方向", "en el otro sentido", "อีกทิศทางหนึ่ง"]),
    ("skew", ["askew", "наискось", "斜向", "en diagonal", "แนวเฉียง"]),
    ("edges", ["U-bars at the edges", "П-образные стержни по краям", "边缘 U 形钢筋", "Varillas en U en los bordes", "เหล็กรูปตัว U ที่ขอบ"]),
    ("edges_do", ["Put them over the edge: one leg to the one net, one to the other. Tie both.", "Наденьте на край: одна ветвь к одной сетке, другая к другой. Привяжите обе.", "套在边缘上：两肢分别贴两层网，并都绑扎。", "Colóquelas en el borde: una rama a cada malla. Amarre las dos.", "สวมที่ขอบ: ขาหนึ่งไปที่ตะแกรงหนึ่ง อีกขาไปอีกตะแกรง ผูกทั้งสอง"]),
    ("rings", ["Level stirrups", "Горизонтальные хомуты", "水平箍筋", "Estribos horizontales", "เหล็กปลอกแนวนอน"]),
    ("rings_do", ["Put them round the ends of the net that are bent up and tie them, one over the other.", "Наденьте на отогнутые вверх концы сетки и привяжите один над другим.", "套在钢筋网上弯的端部，逐层绑扎。", "Póngalos alrededor de los extremos doblados de la malla y amárrelos uno sobre otro.", "สวมรอบปลายตะแกรงที่งอขึ้นแล้วผูก ซ้อนกันขึ้นไป"]),
    ("ties", ["Bars from net to net", "Поперечные стержни", "拉筋", "Varillas entre mallas", "เหล็กยึดระหว่างตะแกรง"]),
    ("ties_do", ["Hook them round the bars of both nets and tie them.", "Зацепите за стержни обеих сеток и привяжите.", "钩住两层网的钢筋并绑扎。", "Engánchelas en las varillas de ambas mallas y amárrelas.", "เกี่ยวรอบเหล็กของทั้งสองตะแกรงแล้วผูก"]),
    ("upright", ["Upright bars", "Вертикальные стержни", "竖向钢筋", "Varillas verticales", "เหล็กแนวตั้ง"]),
    ("upright_do", ["Stand them at the places of the picture and tie them to the net.", "Поставьте на места, как на картинке, и привяжите к сетке.", "按图示位置立好并绑在网上。", "Colóquelas en los lugares de la imagen y amárrelas a la malla.", "ตั้งตามตำแหน่งในภาพแล้วผูกกับตะแกรง"]),
    ("stand", ["Upright bars", "Вертикальные стержни", "竖向钢筋", "Varillas verticales", "เหล็กแนวตั้ง"]),
    ("stand_do", ["Stand them at their marks beside the starters, where there are any, and tie them.", "Поставьте по меткам рядом с выпусками, если они есть, и привяжите.", "按标记立好（有插筋时立在插筋旁）并绑扎。", "Colóquelas según las marcas, junto a las anclas si las hay, y amárrelas.", "ตั้งตามเครื่องหมายข้างเหล็กเดือย (ถ้ามี) แล้วผูก"]),
    ("level", ["Level bars", "Горизонтальные стержни", "水平钢筋", "Varillas horizontales", "เหล็กแนวนอน"]),
    ("level_do", ["Tie them to the upright bars from below up.", "Привяжите к вертикальным снизу вверх.", "自下而上绑扎在竖向钢筋上。", "Amárrelas a las verticales de abajo hacia arriba.", "ผูกกับเหล็กแนวตั้งจากล่างขึ้นบน"]),
    ("askew", ["Slanting bars", "Наклонные стержни", "斜向钢筋", "Varillas inclinadas", "เหล็กเฉียง"]),
    ("askew_do", ["Tie them at the corners of the opening.", "Привяжите у углов проёма.", "绑扎在洞口角部。", "Amárrelas en las esquinas del hueco.", "ผูกที่มุมช่องเปิด"]),
    ("links", ["Links between the faces", "Шпильки между сетками", "双排钢筋拉筋", "Grapas entre las mallas", "เหล็กยึดระหว่างสองผิว"]),
    ("links_do", ["They keep the two nets apart: hook them over the bars where these cross.", "Они держат две сетки на расстоянии: зацепите за стержни на пересечениях.", "它们保持两排钢筋的间距：钩在交叉点上。", "Mantienen separadas las dos mallas: engánchelas en los cruces.", "รักษาระยะระหว่างสองตะแกรง: เกี่ยวที่จุดเหล็กตัดกัน"]),
    ("chairs", ["Chairs under the upper net", "Подставки под верхнюю сетку", "上层网马凳", "Silletas bajo la malla superior", "ตีนการองตะแกรงบน"]),
    ("chairs_do", ["Set {n} chairs, one for each square metre{h}. People walk on the upper net: a chair must not give way.", "Поставьте {n} шт., по одной на квадратный метр{h}. По верхней сетке ходят: подставка не должна складываться.", "放置 {n} 个，每平方米一个{h}。人会踩在上层网上：马凳不得变形。", "Coloque {n} silletas, una por metro cuadrado{h}. Sobre la malla superior se camina: la silleta no debe ceder.", "วางตีนกา {n} ตัว หนึ่งตัวต่อตารางเมตร{h} มีคนเดินบนตะแกรงบน: ตีนกาต้องไม่ยุบ"]),
    ("chair_high", [", {h} mm of height between the nets", ", высота между сетками {h} мм", "，两网之间净高 {h} 毫米", ", altura entre mallas {h} mm", " สูง {h} มม. ระหว่างตะแกรง"]),
    ("starters", ["Starters", "Выпуски", "插筋", "Anclas", "เหล็กเดือย"]),
    ("starters_do", ["Tie them to the net below so that the concrete does not move them. They stand out of the concrete by {f} mm.", "Привяжите внизу к сетке, чтобы бетон их не сдвинул. Над бетоном выступают на {f} мм.", "下端绑在网上，防止浇筑时移位。伸出混凝土 {f} 毫米。", "Amárrelas abajo a la malla para que el concreto no las mueva. Sobresalen {f} mm del concreto.", "ผูกกับตะแกรงล่างเพื่อไม่ให้คอนกรีตดันเคลื่อน ยื่นจากคอนกรีต {f} มม."]),
    ("below", ["Starters from below", "Выпуски снизу", "下部插筋", "Anclas desde abajo", "เหล็กเดือยจากด้านล่าง"]),
    ("below_do", ["All {n} are in place, straight and clean. If one is missing or bent, stop and ask the designer.", "Все {n} шт. на месте, прямые и чистые. Если выпуска нет или он согнут, остановитесь и спросите проектировщика.", "{n} 根全部到位、平直、干净。若缺少或弯曲，停工并询问设计人员。", "Las {n} están en su lugar, rectas y limpias. Si falta una o está doblada, deténgase y pregunte al proyectista.", "ครบ {n} เส้น ตรงและสะอาด ถ้าขาดหรืองอ ให้หยุดและถามผู้ออกแบบ"]),
    ("posts", ["Upright bars", "Вертикальные стержни", "竖向钢筋", "Varillas verticales", "เหล็กแนวตั้ง"]),
    ("posts_do", ["First put all the stirrups over the starters ({t} pcs), they lie at the bottom for now. Then stand the bars beside the starters and tie them.", "Сначала наденьте на выпуски все хомуты ({t} шт.), пусть пока лежат внизу. Потом поставьте стержни к выпускам и свяжите.", "先把全部箍筋（{t} 个）套在插筋上，暂放底部。再把钢筋立在插筋旁并绑扎。", "Primero ponga todos los estribos en las anclas ({t} pzas), por ahora quedan abajo. Luego coloque las varillas junto a las anclas y amárrelas.", "สวมเหล็กปลอกทั้งหมดลงบนเหล็กเดือยก่อน ({t} ปลอก) วางไว้ด้านล่างชั่วคราว แล้วตั้งเหล็กข้างเหล็กเดือยและผูก"]),
    ("cage", ["Long bars of the cage", "Продольные стержни каркаса", "钢筋笼纵筋", "Varillas largas del armado", "เหล็กยาวของโครง"]),
    ("cage_do", ["The cage is tied lying: lay the bars on trestles.", "Каркас вяжут лёжа: положите стержни на козлы.", "钢筋笼平放绑扎：把钢筋放在支架上。", "El armado se amarra acostado: ponga las varillas sobre caballetes.", "ผูกโครงแบบนอน: วางเหล็กบนขาตั้ง"]),
    ("rooted_do", ["The bars begin {d} mm under the element, in what is below it: the cage is put there before that is concreted. It is tied lying: lay the bars on trestles.", "Стержни начинаются на {d} мм ниже элемента, в том, что под ним: каркас ставят туда до его бетонирования. Вяжут каркас лёжа: положите стержни на козлы.", "钢筋从构件底面以下 {d} 毫米处开始：须在下部构件浇筑前放入。钢筋笼平放绑扎：把钢筋放在支架上。", "Las varillas empiezan {d} mm debajo del elemento, dentro de lo que está abajo: el armado se coloca antes de colar aquello. Se amarra acostado: ponga las varillas sobre caballetes.", "เหล็กเริ่มต่ำกว่าชิ้นนี้ {d} มม. ในชิ้นที่อยู่ข้างล่าง: วางโครงก่อนเทชิ้นนั้น ผูกแบบนอน: วางเหล็กบนขาตั้ง"]),
    ("hoops", ["Stirrups at their marks", "Хомуты по меткам", "按标记布置箍筋", "Estribos según las marcas", "เหล็กปลอกตามเครื่องหมาย"]),
    ("up_do", ["Mark the steps with chalk on an upright bar, lift the stirrups one by one and tie them. Turn the hooks to different corners.", "Разметьте шаг мелом на вертикальном стержне, поднимайте хомуты по одному и привязывайте. Крюки хомутов разверните в разные углы.", "在竖筋上用粉笔标出间距，逐个提起箍筋并绑扎。弯钩交错布置在不同角。", "Marque la separación con gis en una varilla vertical, suba los estribos uno por uno y amárrelos. Alterne los ganchos en distintas esquinas.", "ทำเครื่องหมายระยะบนเหล็กตั้งด้วยชอล์ก ยกเหล็กปลอกทีละอันแล้วผูก สลับมุมของตะขอ"]),
    ("hung_do", ["Hang the stirrups on the upper bars at the chalk marks and tie them. Turn the hooks to different sides.", "Повесьте хомуты на верхние стержни по меткам мелом и привяжите. Крюки хомутов разверните в разные стороны.", "按粉笔标记把箍筋挂在上部钢筋上并绑扎。弯钩左右交错。", "Cuelgue los estribos de las varillas superiores en las marcas y amárrelos. Alterne los ganchos.", "แขวนเหล็กปลอกบนเหล็กบนตามเครื่องหมายแล้วผูก สลับด้านของตะขอ"]),
    ("along_do", ["Put the stirrups on the long bars at the chalk marks and tie them. Turn the hooks to different corners.", "Наденьте хомуты на продольные стержни по меткам мелом и привяжите. Крюки хомутов разверните в разные углы.", "按粉笔标记把箍筋套在纵筋上并绑扎。弯钩交错布置在不同角。", "Ponga los estribos en las varillas largas según las marcas y amárrelos. Alterne los ganchos en distintas esquinas.", "สวมเหล็กปลอกบนเหล็กยาวตามเครื่องหมายแล้วผูก สลับมุมของตะขอ"]),
    ("hang", ["Upper bars on trestles", "Верхние стержни на козлах", "上部钢筋放在支架上", "Varillas superiores sobre caballetes", "เหล็กบนบนขาตั้ง"]),
    ("hang_do", ["Lay the upper bars that go through the whole beam on trestles over the formwork: the stirrups will hang on them.", "Положите сквозные верхние стержни на козлы над опалубкой: на них повиснут хомуты.", "把贯通的上部钢筋放在模板上方的支架上：箍筋将挂在上面。", "Ponga las varillas superiores corridas sobre caballetes encima de la cimbra: de ellas colgarán los estribos.", "วางเหล็กบนที่ยาวตลอดคานบนขาตั้งเหนือแบบหล่อ: เหล็กปลอกจะแขวนบนเหล็กนี้"]),
    ("under", ["Lower bars", "Нижние стержни", "下部钢筋", "Varillas inferiores", "เหล็กล่าง"]),
    ("under_do", ["Push them into the stirrups and tie them in the lower corners and between them.", "Просуньте внутрь хомутов и привяжите в нижних углах и между ними.", "穿入箍筋，绑扎在下角及其间。", "Métalas dentro de los estribos y amárrelas en las esquinas inferiores y entre ellas.", "สอดเข้าเหล็กปลอกแล้วผูกที่มุมล่างและระหว่างมุม"]),
    ("more_under", ["More lower bars", "Дополнительные нижние стержни", "附加下部钢筋", "Varillas inferiores adicionales", "เหล็กล่างเพิ่มเติม"]),
    ("side", ["Side bars", "Боковые стержни", "腰筋", "Varillas laterales", "เหล็กข้าง"]),
    ("more_over", ["Upper bars over the supports", "Верхние стержни над опорами", "支座上部钢筋", "Varillas superiores en los apoyos", "เหล็กบนเหนือจุดรองรับ"]),
    ("more", ["Other bars", "Остальные стержни", "其他钢筋", "Otras varillas", "เหล็กอื่น"]),
    ("place_do", ["Put them at the places of the picture and tie them.", "Поставьте на места, как на картинке, и привяжите.", "按图示位置放置并绑扎。", "Colóquelas en los lugares de la imagen y amárrelas.", "วางตามตำแหน่งในภาพแล้วผูก"]),
    ("wear", ["Spacers, then the formwork", "Фиксаторы, затем опалубка", "垫块，然后合模", "Separadores y luego la cimbra", "ลูกปูน แล้วปิดแบบ"]),
    ("wear_do", ["Put the spacers on the outer bars: {n} pcs{c}. Then close the formwork.", "Наденьте фиксаторы на наружные стержни: {n} шт.{c}. Потом закрывайте опалубку.", "在外侧钢筋上安装垫块：{n} 个{c}。然后合模。", "Ponga los separadores en las varillas exteriores: {n} pzas{c}. Después cierre la cimbra.", "ใส่ลูกปูนบนเหล็กชั้นนอก: {n} ลูก{c} แล้วปิดแบบหล่อ"]),
    ("let_down", ["Spacers, then into the formwork", "Фиксаторы, затем в опалубку", "垫块，然后入模", "Separadores y luego a la cimbra", "ลูกปูน แล้ววางลงแบบ"]),
    ("let_down_do", ["Put the spacers on: {n} pcs{c}. Let the cage down: it touches the formwork nowhere.", "Наденьте фиксаторы: {n} шт.{c}. Опустите каркас на место: он нигде не касается опалубки.", "安装垫块：{n} 个{c}。放下钢筋笼：不得接触模板。", "Ponga los separadores: {n} pzas{c}. Baje el armado: no debe tocar la cimbra.", "ใส่ลูกปูน {n} ลูก{c} แล้วหย่อนโครงลง: ต้องไม่แตะแบบหล่อที่ใด"]),
    ("embeds", ["Embedded parts", "Закладные детали", "预埋件", "Piezas embebidas", "แผ่นเหล็กฝัง"]),
    ("embeds_do", ["{l}. Fix them before the concrete comes; their places are on the sheets of the embedded parts.", "{l}. Закрепите до бетона; места даны на листах закладных деталей.", "{l}。浇筑前固定；位置见预埋件图。", "{l}. Fíjelas antes del colado; sus lugares están en las hojas de piezas embebidas.", "{l} ยึดก่อนเทคอนกรีต ตำแหน่งอยู่ในแผ่นแบบแผ่นเหล็กฝัง"]),
    // ---- a row
    ("row", ["pos. {m}: ⌀{d}{s}, {l} mm long, {n} pcs", "поз. {m}: ⌀{d}{s}, длина {l} мм, {n} шт.", "编号 {m}：⌀{d}{s}，长 {l} 毫米，{n} 根", "pos. {m}: ⌀{d}{s}, largo {l} mm, {n} pzas", "เบอร์ {m}: ⌀{d}{s} ยาว {l} มม. {n} เส้น"]),
    ("row_none", ["⌀{d}{s}, {l} mm long, {n} pcs", "⌀{d}{s}, длина {l} мм, {n} шт.", "⌀{d}{s}，长 {l} 毫米，{n} 根", "⌀{d}{s}, largo {l} mm, {n} pzas", "⌀{d}{s} ยาว {l} มม. {n} เส้น"]),
    ("at_step", [", step {s} mm", ", шаг {s} мм", "，间距 {s} 毫米", ", separación {s} mm", " ระยะ {s} มม."]),
    ("in_places", [" (in places {s})", " (местами {s})", "（局部 {s}）", " (en partes {s})", " (บางแห่ง {s})"]),
    ("both", [" (at both faces together)", " (у двух граней вместе)", "（两侧合计）", " (en las dos caras juntas)", " (รวมสองผิว)"]),
    ("zone", ["{a}–{b}: step {s} mm, {n} pcs", "{a}–{b}: шаг {s} мм, {n} шт.", "{a}–{b}：间距 {s} 毫米，{n} 个", "{a}–{b}: separación {s} mm, {n} pzas", "{a}–{b}: ระยะ {s} มม. {n} เส้น"]),
    ("zone_up", ["Stirrups, mm above the bottom", "Хомуты, мм от низа", "箍筋，距底部（毫米）", "Estribos, mm desde abajo", "เหล็กปลอก มม. จากด้านล่าง"]),
    ("zone_long", ["Stirrups, mm from the end “0”", "Хомуты, мм от торца «0»", "箍筋，距“0”端（毫米）", "Estribos, mm desde el extremo «0»", "เหล็กปลอก มม. จากปลาย “0”"]),
    ("zone_off", [", tolerance ±{o} mm", ", допуск ±{o} мм", "，允许偏差 ±{o} 毫米", ", tolerancia ±{o} mm", " คลาดเคลื่อน ±{o} มม."]),
    // ---- the checks
    ("c_bars", ["Diameter and class", "Диаметр и класс стали", "直径与等级", "Diámetro y grado", "ขนาดและชั้นคุณภาพ"]),
    ("c_bars_how", ["Compare with the tag of the bundle. Over its ribs a bar is thicker than its number.", "Сверьте с биркой пачки. По рёбрам стержень толще своего номера.", "与钢筋标牌核对。带肋钢筋外径大于公称直径。", "Compare con la etiqueta del atado. Sobre las corrugaciones la varilla es más gruesa que su número.", "เทียบกับป้ายของมัดเหล็ก วัดที่บั้งเหล็กจะหนากว่าขนาดระบุ"]),
    ("c_count", ["How many bars", "Сколько стержней", "钢筋根数", "Cuántas varillas", "จำนวนเหล็ก"]),
    ("c_count_how", ["Count from edge to edge.", "Считайте от края до края.", "从一边数到另一边。", "Cuente de borde a borde.", "นับจากขอบถึงขอบ"]),
    ("c_spacing", ["Step of the bars", "Шаг стержней", "钢筋间距", "Separación de las varillas", "ระยะห่างเหล็ก"]),
    ("c_spacing_how", ["Put the tape along ten steps at three places.", "Приложите рулетку сразу к десяти шагам в трёх местах.", "在三处用卷尺一次量十个间距。", "Ponga la cinta sobre diez separaciones en tres lugares.", "วางตลับเมตรวัดสิบช่วงพร้อมกัน สามตำแหน่ง"]),
    ("c_cover", ["Concrete over the bars", "Защитный слой", "保护层", "Recubrimiento", "ระยะหุ้มคอนกรีต"]),
    ("c_cover_how", ["Measure from the board to the nearest bar at five places.", "Измерьте от доски до ближайшего стержня в пяти местах.", "在五处测量模板到最近钢筋的距离。", "Mida de la cimbra a la varilla más cercana en cinco lugares.", "วัดจากแบบหล่อถึงเหล็กที่ใกล้ที่สุด ห้าตำแหน่ง"]),
    ("c_laps", ["Laps", "Нахлёст стержней", "搭接长度", "Traslapes", "ระยะทาบ"]),
    ("c_laps_how", ["Measure how far two bars lie side by side. Each lap is tied at both ends and in its middle.", "Измерьте, сколько два стержня лежат рядом. Каждый нахлёст связан по концам и в середине.", "测量两根钢筋并排的长度。每个搭接在两端和中间绑扎。", "Mida cuánto van juntas dos varillas. Cada traslape se amarra en los extremos y en medio.", "วัดระยะที่เหล็กสองเส้นวางคู่กัน ทุกจุดทาบผูกที่ปลายทั้งสองและตรงกลาง"]),
    ("c_props", ["Chairs and spacers", "Подставки и фиксаторы", "马凳与垫块", "Silletas y separadores", "ตีนกาและลูกปูน"]),
    ("c_props_how", ["Step on the upper net: it must not sink. No bar lies on the board.", "Наступите на верхнюю сетку: она не должна просесть. Ни один стержень не лежит на доске.", "踩在上层网上：不得下沉。任何钢筋不得贴模板。", "Pise la malla superior: no debe hundirse. Ninguna varilla toca la cimbra.", "เหยียบตะแกรงบน: ต้องไม่ยุบ ไม่มีเหล็กเส้นใดวางบนแบบ"]),
    ("c_spacers_how", ["No bar touches the board.", "Ни один стержень не касается доски.", "任何钢筋不得接触模板。", "Ninguna varilla toca la cimbra.", "ไม่มีเหล็กเส้นใดแตะแบบหล่อ"]),
    ("c_through", ["Starters and embedded parts", "Выпуски и закладные", "插筋与预埋件", "Anclas y piezas embebidas", "เหล็กเดือยและแผ่นเหล็กฝัง"]),
    ("c_through_how", ["They are tied and do not move under the hand.", "Они закреплены и не сдвигаются рукой.", "已固定，用手推不动。", "Están fijas y no se mueven con la mano.", "ยึดแน่น ใช้มือดันไม่ขยับ"]),
    ("c_clean", ["Clean and tied", "Чистота и вязка", "清洁与绑扎", "Limpieza y amarre", "ความสะอาดและการผูก"]),
    ("c_clean_how", ["No loose rust, ice, oil or earth on the bars, no litter or water in the formwork. The cage does not sway under the hand.", "На стержнях нет отслоившейся ржавчины, льда, масла и земли, в опалубке нет мусора и воды. Каркас не шатается рукой.", "钢筋无浮锈、冰、油污和泥土，模板内无杂物和积水。钢筋骨架用手推不晃动。", "Sin óxido suelto, hielo, aceite ni tierra en las varillas, sin basura ni agua en la cimbra. El armado no se mueve con la mano.", "เหล็กไม่มีสนิมร่อน น้ำแข็ง น้ำมัน หรือดิน ในแบบไม่มีขยะหรือน้ำ โครงเหล็กไม่โยกเมื่อใช้มือดัน"]),
    ("pcs", ["{n} pcs", "{n} шт.", "{n}", "{n} pzas", "{n} ชิ้น"]),
    ("off", ["{s} mm{p}, ±{o} mm", "{s} мм{p}, допуск ±{o} мм", "{s} 毫米{p}，允许偏差 ±{o} 毫米", "{s} mm{p}, tolerancia ±{o} mm", "{s} มม.{p} คลาดเคลื่อน ±{o} มม."]),
    ("ten", ["ten steps {t} mm", "десять шагов {t} мм", "十个间距 {t} 毫米", "diez separaciones {t} mm", "สิบช่วง {t} มม."]),
    ("cover_below", ["from below", "снизу", "底部", "abajo", "ด้านล่าง"]),
    ("cover_above", ["from above", "сверху", "顶部", "arriba", "ด้านบน"]),
    ("cover_ties", ["to the stirrup", "до хомута", "至箍筋", "al estribo", "ถึงเหล็กปลอก"]),
    ("cover_bars", ["to the bar", "до стержня", "至钢筋", "a la varilla", "ถึงเหล็กเส้น"]),
    ("cover_off", ["{s} mm, from {a} to {b} mm", "{s} мм, можно от {a} до {b} мм", "{s} 毫米，允许 {a}–{b} 毫米", "{s} mm, se admite de {a} a {b} mm", "{s} มม. ยอมให้ {a} ถึง {b} มม."]),
    ("cover_least", ["{s} mm, not less", "{s} мм, не меньше", "不小于 {s} 毫米", "{s} mm, no menos", "{s} มม. ห้ามน้อยกว่า"]),
    ("lap", ["⌀{d}: {l} mm, not less than {a} mm", "⌀{d}: {l} мм, не меньше {a} мм", "⌀{d}：{l} 毫米，不小于 {a} 毫米", "⌀{d}: {l} mm, no menos de {a} mm", "⌀{d}: {l} มม. ไม่น้อยกว่า {a} มม."]),
    ("lap_below", ["with the starters ⌀{d}: {l} mm, not less than {a} mm", "с выпусками снизу ⌀{d}: {l} мм, не меньше {a} мм", "与下部插筋 ⌀{d}：{l} 毫米，不小于 {a} 毫米", "con las anclas ⌀{d}: {l} mm, no menos de {a} mm", "กับเหล็กเดือย ⌀{d}: {l} มม. ไม่น้อยกว่า {a} มม."]),
    ("chairs_n", ["chairs {n} pcs{h}", "подставки {n} шт.{h}", "马凳 {n} 个{h}", "silletas {n} pzas{h}", "ตีนกา {n} ตัว{h}"]),
    ("spacers_n", ["spacers {n} pcs", "фиксаторы {n} шт.", "垫块 {n} 个", "separadores {n} pzas", "ลูกปูน {n} ลูก"]),
    ("all_same", ["everywhere {s}", "везде {s}", "全部 {s}", "en todo {s}", "ทุกที่ {s}"]),
    ("deep_n", ["⌀{d}: {n} pcs, {i} mm in the concrete, {f} mm over it", "⌀{d}: {n} шт., в бетоне {i} мм, над бетоном {f} мм", "⌀{d}：{n} 根，埋入 {i} 毫米，伸出 {f} 毫米", "⌀{d}: {n} pzas, {i} mm dentro del concreto, {f} mm fuera", "⌀{d}: {n} เส้น อยู่ในคอนกรีต {i} มม. เหนือคอนกรีต {f} มม."]),
    ("out_n", ["⌀{d}: {n} pcs, stand out by {f} mm", "⌀{d}: {n} шт., выступают на {f} мм", "⌀{d}：{n} 根，伸出 {f} 毫米", "⌀{d}: {n} pzas, sobresalen {f} mm", "⌀{d}: {n} เส้น ยื่นออก {f} มม."]),
    ("knots", ["places where bars cross: {n}", "пересечений стержней: {n}", "钢筋交叉点：{n}", "cruces de varillas: {n}", "จุดที่เหล็กตัดกัน: {n}"]),
    ("s_wear", [", {c}", ", {c}", "，{c}", ", {c}", " {c}"]),
    ("by_table", ["SP 70.13330.2012, table 5.10", "СП 70.13330.2012, табл. 5.10", "SP 70.13330.2012 表 5.10", "SP 70.13330.2012, tabla 5.10", "SP 70.13330.2012 ตาราง 5.10"]),
    ("by_clean", ["SP 70.13330.2012, 5.16.18", "СП 70.13330.2012, п. 5.16.18", "SP 70.13330.2012 第 5.16.18 条", "SP 70.13330.2012, 5.16.18", "SP 70.13330.2012 ข้อ 5.16.18"]),
    ("parapet", ["Parapet", "Парапет", "女儿墙", "Pretil", "ราวกันตก"]),
    ("ground", ["Ground slab", "Пол по грунту", "地坪板", "Firme", "พื้นวางบนดิน"]),
    // ---- a mistake and what it costs
    ("bar", ["a bar is forgotten or thinner than it should be", "забыть стержень или взять тоньше", "漏放一根钢筋或用了较细的钢筋", "se olvida una varilla o se pone una más delgada", "ลืมเหล็กหนึ่งเส้นหรือใช้เส้นเล็กกว่า"]),
    ("bottom", ["every second lower bar is forgotten", "забыть каждый второй нижний стержень", "漏放每隔一根的下部钢筋", "se olvida una de cada dos varillas inferiores", "ลืมเหล็กล่างเส้นเว้นเส้น"]),
    ("top", ["every second upper bar is forgotten", "забыть каждый второй верхний стержень", "漏放每隔一根的上部钢筋", "se olvida una de cada dos varillas superiores", "ลืมเหล็กบนเส้นเว้นเส้น"]),
    ("bottom_one", ["a lower bar is forgotten or thinner than it should be", "забыть нижний стержень или взять тоньше", "漏放一根下部钢筋或用了较细的钢筋", "se olvida una varilla inferior o se pone una más delgada", "ลืมเหล็กล่างหนึ่งเส้นหรือใช้เส้นเล็กกว่า"]),
    ("top_one", ["an upper bar over a support is forgotten or thinner than it should be", "забыть верхний стержень над опорой или взять тоньше", "漏放一根支座上部钢筋或用了较细的钢筋", "se olvida una varilla superior del apoyo o se pone una más delgada", "ลืมเหล็กบนเหนือจุดรองรับหรือใช้เส้นเล็กกว่า"]),
    ("trodden", ["the upper bars are trodden down", "втоптать верхние стержни вниз", "上部钢筋被踩下", "se pisan y bajan las varillas superiores", "เหล็กบนถูกเหยียบจมลง"]),
    ("sparse", ["the stirrups stand twice as far apart", "поставить хомуты вдвое реже", "箍筋间距加大一倍", "los estribos se ponen al doble de separación", "วางเหล็กปลอกห่างเป็นสองเท่า"]),
    ("concrete", ["the concrete is weaker than was ordered", "бетон окажется слабее заказанного", "混凝土强度低于订购等级", "el concreto es más débil que el pedido", "คอนกรีตมีกำลังต่ำกว่าที่สั่ง"]),
    ("pile", ["the pile stands 100 mm away from its place", "свая уйдёт в сторону на 100 мм", "桩位偏移 100 毫米", "el pilote queda a 100 mm de su lugar", "เสาเข็มเยื้องจากตำแหน่ง 100 มม."]),
    ("falls", ["Check twice here. If {m}, it carries only {c} of the loads and falls.", "Здесь проверьте дважды. Если {m}, элемент держит только {c} нагрузок и упадёт.", "此处须检查两遍。如果{m}，构件只能承受 {c} 倍荷载，将会倒塌。", "Revise dos veces aquí. Si {m}, soporta solo {c} de las cargas y se cae.", "ตรวจสองครั้งที่นี่ ถ้า{m} ชิ้นนี้รับได้เพียง {c} ของน้ำหนักบรรทุกและจะพัง"]),
    ("stands", ["Check twice here. If {m}, it carries {c} of the loads.", "Здесь проверьте дважды. Если {m}, элемент держит {c} нагрузок.", "此处须检查两遍。如果{m}，构件能承受 {c} 倍荷载。", "Revise dos veces aquí. Si {m}, soporta {c} de las cargas.", "ตรวจสองครั้งที่นี่ ถ้า{m} ชิ้นนี้รับได้ {c} ของน้ำหนักบรรทุก"]),
    ("forgives", ["The most delicate place of the house. If {m}, it still carries {c} of all the loads: the house forgives any one mistake.", "Самое чувствительное место дома. Если {m}, элемент ещё держит {c} всех нагрузок: дом прощает любую одну ошибку.", "全屋最敏感处。如果{m}，构件仍能承受 {c} 倍总荷载：任何单一失误都不致倒塌。", "El lugar más delicado de la casa. Si {m}, aún soporta {c} de todas las cargas: la casa perdona cualquier error único.", "จุดที่อ่อนไหวที่สุดของบ้าน ถ้า{m} ชิ้นนี้ยังรับได้ {c} ของน้ำหนักทั้งหมด: บ้านทนต่อความผิดพลาดใดก็ได้หนึ่งครั้ง"]),
    ("k_bottom", ["lower bars are forgotten", "забыть нижние стержни", "漏放下部钢筋", "se olvidan varillas inferiores", "ลืมเหล็กล่าง"]),
    ("k_top", ["upper bars are forgotten", "забыть верхние стержни", "漏放上部钢筋", "se olvidan varillas superiores", "ลืมเหล็กบน"]),
    ("leaves", ["If {m}, it still carries {c} of the loads.", "Если {m}, элемент ещё держит {c} нагрузок.", "如果{m}，构件仍能承受 {c} 倍荷载。", "Si {m}, aún soporta {c} de las cargas.", "ถ้า{m} ชิ้นนี้ยังรับได้ {c} ของน้ำหนักบรรทุก"]),
    ("leaves_not", ["If {m}, it carries only {c} of the loads and falls.", "Если {m}, элемент держит только {c} нагрузок и упадёт.", "如果{m}，构件只能承受 {c} 倍荷载，将会倒塌。", "Si {m}, soporta solo {c} de las cargas y se cae.", "ถ้า{m} ชิ้นนี้รับได้เพียง {c} ของน้ำหนักบรรทุกและจะพัง"]),
    ("same_mark", ["In the file the mark is {m}, but the bars here differ from the others with this mark: look at the numbers of the bars.", "В файле марка {m}, но стержни здесь не те, что у других с этой маркой: сверяйте номера стержней.", "文件中的代号为 {m}，但此处钢筋与同代号的其他构件不同：请核对钢筋编号。", "En el archivo la marca es {m}, pero las varillas aquí no son las de los demás con esta marca: compare los números de las varillas.", "ในไฟล์ใช้เครื่องหมาย {m} แต่เหล็กที่นี่ไม่เหมือนชิ้นอื่นที่ใช้เครื่องหมายเดียวกัน: ให้ตรวจหมายเลขเหล็ก"]),
    // ---- the report
    ("r_title", ["Reinforcement before concreting", "Проверка арматуры перед бетонированием", "浇筑前钢筋检查", "Revisión del armado antes del colado", "การตรวจเหล็กเสริมก่อนเทคอนกรีต"]),
    ("r_steps", ["Assembly of the reinforcement by steps", "Сборка арматуры по шагам", "钢筋分步绑扎", "Armado paso a paso", "การประกอบเหล็กเสริมทีละขั้นตอน"]),
    ("r_model", ["Model", "Модель", "模型", "Modelo", "โมเดล"]),
    ("r_date", ["Made on", "Составлено", "编制日期", "Elaborado", "จัดทำเมื่อ"]),
    ("r_mark", ["Mark", "Марка", "代号", "Marca", "เครื่องหมาย"]),
    ("r_element", ["Element", "Элемент", "构件", "Elemento", "ชิ้นส่วน"]),
    ("r_storey", ["Storey", "Этаж", "楼层", "Nivel", "ชั้น"]),
    ("r_mass", ["Steel, kg", "Сталь, кг", "钢筋，千克", "Acero, kg", "เหล็ก กก."]),
    ("r_right", ["Right", "Верно", "合格", "Bien", "ถูกต้อง"]),
    ("r_wrong", ["Wrong", "Неверно", "不合格", "Mal", "ผิด"]),
    ("r_left", ["Not looked at", "Не проверено", "未检查", "Sin revisar", "ยังไม่ได้ตรวจ"]),
    ("r_old", ["The model has changed since", "Модель с тех пор изменена", "模型此后已更改", "El modelo cambió después", "โมเดลเปลี่ยนหลังจากนั้น"]),
    ("r_check", ["What is looked at", "Что проверяют", "检查项目", "Qué se revisa", "สิ่งที่ตรวจ"]),
    ("r_want", ["By the model", "По модели", "模型要求", "Según el modelo", "ตามโมเดล"]),
    ("r_answer", ["Result", "Результат", "结果", "Resultado", "ผล"]),
    ("r_step", ["Step {n} of {k}", "Шаг {n} из {k}", "第 {n} 步，共 {k} 步", "Paso {n} de {k}", "ขั้นตอนที่ {n} จาก {k}"]),
    ("r_concrete", ["Concrete {c}, {v} m³", "Бетон {c}, {v} м³", "混凝土 {c}，{v} 立方米", "Concreto {c}, {v} m³", "คอนกรีต {c}, {v} ลบ.ม."]),
    ("r_steel", ["{n} bars, {k} kg", "Стержней {n}, {k} кг", "钢筋 {n} 根，{k} 千克", "{n} varillas, {k} kg", "เหล็ก {n} เส้น {k} กก."]),
    ("r_voice", ["a recording is with note {n}", "запись голоса в замечании {n}", "备注 {n} 中有录音", "hay una grabación en la nota {n}", "มีเสียงบันทึกในข้อสังเกต {n}"]),
    ("r_photo", ["Photograph", "Фото", "照片", "Foto", "ภาพถ่าย"]),
    ("r_sources", ["How far a bar may lie from its place: SP 70.13330.2012, table 5.10.", "Допуски: СП 70.13330.2012, таблица 5.10.", "允许偏差：SP 70.13330.2012 表 5.10。", "Tolerancias: SP 70.13330.2012, tabla 5.10.", "ค่าคลาดเคลื่อนที่ยอมให้: SP 70.13330.2012 ตาราง 5.10"]),
    ("r_danger", ["What a mistake costs is what the calculation of SIKKATU says.", "Цена ошибки взята из расчёта SIKKATU.", "失误后果取自 SIKKATU 计算。", "El costo de un error es el que da el cálculo de SIKKATU.", "ผลของความผิดพลาดมาจากการคำนวณของ SIKKATU"]),
    ("a_title", ["For the certificate of hidden works", "Сведения для акта освидетельствования скрытых работ", "隐蔽工程验收资料", "Datos para el acta de trabajos ocultos", "ข้อมูลสำหรับใบรับรองงานที่ถูกปิดทับ"]),
    ("a_says", ["The program has filled in only what the model says. Names, dates, certificates and signatures are written by those who sign.", "Программа заполнила только то, что есть в модели. Фамилии, даты, сертификаты и подписи вписывают те, кто подписывает.", "程序只填写模型中的内容。姓名、日期、证书和签字由签字人填写。", "El programa llenó solo lo que dice el modelo. Nombres, fechas, certificados y firmas los escriben quienes firman.", "โปรแกรมกรอกเฉพาะสิ่งที่อยู่ในโมเดล ชื่อ วันที่ ใบรับรอง และลายเซ็นเขียนโดยผู้ลงนาม"]),
    ("a_object", ["Building", "Объект", "工程名称", "Obra", "อาคาร"]),
    ("a_works", ["Works shown", "К освидетельствованию предъявлены работы", "报验工程", "Trabajos presentados", "งานที่เสนอตรวจ"]),
    ("a_works_are", ["Reinforcement of: {l}", "Армирование: {l}", "钢筋工程：{l}", "Armado de: {l}", "งานเหล็กเสริม: {l}"]),
    ("a_design", ["Done by the design", "Работы выполнены по проектной документации", "设计文件", "Según el proyecto", "ทำตามแบบ"]),
    ("a_steel", ["Materials", "Применены материалы", "材料", "Materiales", "วัสดุ"]),
    ("a_certs", ["Certificates of the steel", "Сертификаты и паспорта на сталь", "钢筋质量证明", "Certificados del acero", "ใบรับรองเหล็ก"]),
    ("a_dates", ["Begun, finished", "Даты начала и окончания работ", "开工、完工日期", "Inicio y término", "วันเริ่มและวันเสร็จ"]),
    ("a_next", ["The next works allowed", "Разрешается производство последующих работ", "准许进行后续工程", "Se autorizan los trabajos siguientes", "อนุญาตงานถัดไป"]),
    ("a_next_is", ["Concreting", "Бетонирование", "浇筑混凝土", "Colado", "การเทคอนกรีต"]),
    ("a_who", ["Position, name", "Должность, фамилия", "职务、姓名", "Cargo, nombre", "ตำแหน่ง ชื่อ"]),
    ("a_sign", ["Signature", "Подпись", "签字", "Firma", "ลายเซ็น"]),
    ("a_when", ["Date", "Дата", "日期", "Fecha", "วันที่"]),
    ("a_builder", ["Builder", "Строительство", "施工单位", "Constructor", "ผู้รับจ้าง"]),
    ("a_client", ["Technical control of the client", "Строительный контроль заказчика", "建设单位监理", "Supervisión del cliente", "ผู้ควบคุมงานของเจ้าของ"]),
    ("a_designer", ["Designer", "Проектировщик", "设计单位", "Proyectista", "ผู้ออกแบบ"]),
];

pub(crate) fn word(lang: &str, key: &str) -> &'static str {
    let i = crate::sheet::form::TONGUES.iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

/// A sentence with its places filled.
pub(crate) fn put(lang: &str, key: &str, with: &[(&str, &str)]) -> String {
    with.iter().fold(word(lang, key).to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

pub(crate) fn decimal(x: f64, digits: usize, lang: &str) -> String {
    let s = format!("{x:.digits$}");
    if tongue(lang) == "ru" { s.replace('.', ",") } else { s }
}

/// A diameter: 12, 9.5.
fn thick(d: f64, lang: &str) -> String {
    let s = decimal((d * 10.0).round() / 10.0, 1, lang);
    s.trim_end_matches('0').trim_end_matches(['.', ',']).to_string()
}

fn whole(x: f64) -> String {
    let n = (x + 1e-6).round();
    format!("{}{:.0}", if n < 0.0 { "−" } else { "" }, n.abs())
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// So far may bars at one step be from their places, millimetres: a quarter of the step, not more than 50; stirrups by a 25th
/// of the height of the section, not more than 25.
fn step_off(step: f64) -> f64 {
    (step / 4.0).min(50.0).floor()
}

fn hoop_off(high: f64) -> f64 {
    (high / 25.0).min(25.0).floor()
}

/// From where to where the concrete over a bar may be, by what it should be and how thick the element is. Of a thin one in a
/// thick element the table says only that it is not less.
fn cover_off(cover: f64, thick: f64) -> (f64, Option<f64>) {
    let k = [100.0, 200.0, 300.0].iter().position(|t| thick <= *t).unwrap_or(3);
    // the table speaks of whole millimetres
    let c = cover.round();
    if c <= 15.0 {
        (cover, [Some(4.0), Some(5.0), None, None][k].map(|m| cover + m))
    } else if c <= 20.0 {
        (cover - [3.0, 3.0, 3.0, 5.0][k], Some(cover + [4.0, 8.0, 10.0, 15.0][k]))
    } else {
        (cover - 5.0, Some(cover + [4.0, 8.0, 10.0, 15.0][k]))
    }
}

/// Where the tolerances are, and where it stands how clean the bars are to be.
const TABLE: &str = "by_table";
const CLEAN: &str = "by_clean";

/// One thing that is looked at before the concrete comes.
#[derive(Clone, Debug)]
pub(crate) struct Check {
    pub what: &'static str,
    pub title: String,
    pub want: Vec<String>,
    pub how: String,
    /// The table or the clause that a tolerance is from, as [`WORDS`] have it.
    pub by: Option<&'static str>,
    /// The numbers without words: they are what an answer belongs to.
    pub values: J,
}

impl Check {
    /// Of the numbers: another one when the model wants something else.
    pub fn stamp(&self) -> String {
        let mut h = crc32fast::Hasher::new();
        h.update(self.values.to_string().as_bytes());
        format!("{:08x}", h.finalize())
    }

    pub fn label(&self) -> String {
        format!("{LABEL}{}:{}", self.what, self.stamp())
    }
}

/// The mistakes that a look at each of the checks finds.
fn finds(check: &str) -> &'static [&'static str] {
    match check {
        "count" => &["bar", "bottom", "top"],
        "bars" => &["bar"],
        "spacing" => &["ties"],
        "props" => &["trodden"],
        _ => &[],
    }
}

fn is_step(what: &str) -> bool {
    !matches!(what, "forms" | "wear" | "let_down" | "chairs" | "embeds" | "below")
}

/// Where some of the bars lie at another step: which.
fn elsewhere(step: f64, of: Option<(f64, f64)>, lang: &str) -> String {
    let far = |x: f64| (x - step).abs() > 5.0;
    let said = match of {
        Some((a, b)) if far(a) && far(b) => format!("{}–{}", whole(a), whole(b)),
        Some((a, _)) if far(a) => whole(a),
        Some((_, b)) if far(b) => whole(b),
        _ => return String::new(),
    };
    put(lang, "in_places", &[("s", &said)])
}

impl Row {
    fn json(&self) -> J {
        let mut o = json!({"mark": self.mark, "diameter": r1(self.diameter), "steel": self.steel, "length": self.length.round(), "count": self.count, "guids": self.guids});
        if let Some(s) = self.step { o["step"] = json!(s.round()); }
        if let Some((a, b)) = self.steps { o["steps"] = json!([a.round(), b.round()]); }
        o
    }


    fn text(&self, lang: &str) -> String {
        let steel = if self.steel.is_empty() { String::new() } else { format!(" {}", self.steel) };
        let mut s = put(lang, if self.mark.is_empty() { "row_none" } else { "row" }, &[("m", &self.mark), ("d", &thick(self.diameter, lang)), ("s", &steel), ("l", &whole(self.length)), ("n", &self.count.to_string())]);
        if let Some(step) = self.step {
            s += &put(lang, "at_step", &[("s", &whole(step))]);
            s += &elsewhere(step, self.steps, lang);
        }
        s
    }
}

impl Step {
    pub fn title(&self, lang: &str) -> String {
        let key = if self.what == "skew" { "askew" } else { self.what };
        put(lang, key, &[("w", self.way.map_or("", |w| word(lang, w)))])
    }

    /// The bars of the step.
    pub fn guids(&self) -> Vec<String> {
        self.rows.iter().flat_map(|r| r.guids.iter().cloned()).chain(self.more.iter().cloned()).collect()
    }

    /// Where the places of the stirrups are measured from.
    fn zones_head(&self, lang: &str) -> &'static str {
        word(lang, if matches!(self.way, Some("up" | "lying")) { "zone_up" } else { "zone_long" })
    }

    fn zones(&self, lang: &str) -> Vec<String> {
        self.zones.iter().map(|z| {
            put(lang, "zone", &[("a", &whole(z.from)), ("b", &whole(z.to)), ("s", &whole(z.step)), ("n", &z.n.to_string())]) + &elsewhere(z.step, z.of, lang)
        }).collect()
    }
}

/// How far bars stand out: one number, or from the least to the most.
fn far(o: &Out) -> String {
    if o.most - o.least < 5.0 { whole(o.least) } else { format!("{}–{}", whole(o.least), whole(o.most)) }
}

impl Elem {
    /// «Column Км1», with the name of the model where it has no mark.
    pub fn title(&self, lang: &str) -> String {
        let what = self.called.map_or_else(|| concrete::word(lang, &format!("one_{}", self.kind)), |c| word(lang, c));
        format!("{what} {}", self.mark).trim().to_string()
    }

    /// The concrete that the spacers keep: of what lies in its form that under it.
    fn covers(&self, lies: bool, lang: &str) -> String {
        self.cover.iter().filter(|c| !lies || c.0 == "below").map(|(k, c)| format!("{} {}", word(lang, &format!("cover_{k}")), unit(whole(*c), lang))).collect::<Vec<_>>().join(", ")
    }

    /// What is done in the step `i`, and what is taken for it.
    pub fn step_text(&self, i: usize, lang: &str) -> (String, Vec<String>) {
        let s = &self.steps[i];
        let n = s.count.to_string();
        let covers = { let c = self.covers(s.what == "forms", lang); if c.is_empty() { c } else { put(lang, "s_wear", &[("c", &c)]) } };
        let first = !self.steps[..i].iter().any(|o| o.what == s.what);
        let key = match s.what {
            "lower" | "upper" if !first => "then_do".to_string(),
            "hoops" => format!("{}_do", s.way.filter(|w| *w != "lying").unwrap_or("along")),
            "cage" if s.way.is_some() => "rooted_do".to_string(),
            "more_under" | "more_over" | "side" | "more" => "place_do".to_string(),
            "skew" => "askew_do".to_string(),
            what => format!("{what}_do"),
        };
        let high = s.high.map_or(String::new(), |h| put(lang, "chair_high", &[("h", &whole(h))]));
        let hoops = self.steps.iter().filter(|o| o.what == "hoops").map(|o| o.count).sum::<usize>().to_string();
        let stand = self.out.iter().fold(Out { least: f64::INFINITY, ..Out::default() }, |a, o| Out { least: a.least.min(o.least), most: a.most.max(o.most), ..a });
        let list = self.embeds.iter().map(|(m, n)| format!("{m}: {}", put(lang, "pcs", &[("n", &n.to_string())]))).collect::<Vec<_>>().join(", ");
        let text = put(lang, &key, &[("n", &n), ("c", &covers), ("h", &high), ("t", &hoops), ("f", &far(&stand)), ("l", &list), ("d", &s.high.map(whole).unwrap_or_default())]).replace("..", ".");
        let mut take: Vec<String> = s.rows.iter().map(|r| r.text(lang)).collect();
        if s.faces > 1 {
            take.iter_mut().for_each(|t| t.push_str(word(lang, "both")));
        }
        if s.what == "below" {
            take = self.below.iter().map(|o| format!("⌀{}: {}", thick(o.diameter, lang), put(lang, "pcs", &[("n", &o.count.to_string())]))).collect();
        }
        if !s.zones.is_empty() {
            take.push(format!("{}:", s.zones_head(lang)));
            take.extend(s.zones(lang));
        }
        (text, take)
    }

    /// What is looked at before the concrete comes: from five to eight things.
    pub fn checks(&self, lang: &str) -> Vec<Check> {
        let mut out = Vec::new();
        let mut add = |what: &'static str, how: &str, by: Option<&'static str>, want: Vec<String>, values: Vec<J>| {
            // what is said of each step alike is said once
            let tails: Vec<&str> = want.iter().filter_map(|w| w.split_once(if how == "c_spacing_how" { ", ⌀" } else { ": " })).map(|w| w.1).collect();
            let want = match tails[..] {
                [first, _, ..] if ["bars", "spacing"].contains(&what) && tails.len() == want.len() && tails.iter().all(|t| *t == first) => {
                    vec![put(lang, "all_same", &[("s", &format!("{}{first}", if what == "spacing" { "⌀" } else { "" }))])]
                }
                _ => want,
            };
            if !want.is_empty() {
                out.push(Check { what, title: word(lang, &format!("c_{what}")).to_string(), want, how: word(lang, how).to_string(), by, values: J::Array(values) });
            }
        };
        let steps: Vec<(usize, &Step)> = self.steps.iter().enumerate().filter(|s| is_step(s.1.what)).collect();
        // ---- the diameter and the class, how many
        let (mut bars, mut bars_n, mut count, mut count_n) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (i, s) in &steps {
            let mut kinds: Vec<(i64, &str)> = s.rows.iter().map(|r| ((r.diameter * 10.0).round() as i64, r.steel.as_str())).collect();
            kinds.sort_by(|a, b| b.cmp(a));
            kinds.dedup();
            let said = kinds.iter().map(|(d, s)| format!("⌀{} {s}", thick(*d as f64 / 10.0, lang)).trim().to_string()).collect::<Vec<_>>();
            bars.push(format!("{}: {}", s.title(lang), said.join(", ")));
            bars_n.extend(kinds.iter().map(|(d, k)| json!({"step": i + 1, "diameter": *d as f64 / 10.0, "steel": k})));
            // those of each diameter where there are some
            let by: Vec<(i64, usize)> = kinds.iter().map(|k| (k.0, s.rows.iter().filter(|r| ((r.diameter * 10.0).round() as i64, r.steel.as_str()) == *k).map(|r| r.count).sum())).collect();
            let n = |n: usize| put(lang, "pcs", &[("n", &n.to_string())]);
            let said = match by[..] { [(_, all)] => n(all), _ => by.iter().map(|(d, k)| format!("⌀{} {}", thick(*d as f64 / 10.0, lang), n(*k))).collect::<Vec<_>>().join(", ") };
            count.push(format!("{}: {said}", s.title(lang)));
            count_n.extend(by.iter().map(|(d, n)| json!({"step": i + 1, "diameter": *d as f64 / 10.0, "count": n})));
        }
        add("bars", "c_bars_how", None, bars, bars_n);
        add("count", "c_count_how", None, count, count_n);
        // ---- the steps
        let (mut want, mut values) = (Vec::new(), Vec::new());
        let high = self.size.get(1).copied().unwrap_or(0.0);
        for (i, s) in &steps {
            if s.what == "hoops" {
                let off = hoop_off(high);
                if !s.zones.is_empty() {
                    want.push(format!("{}{}:", s.zones_head(lang), put(lang, "zone_off", &[("o", &whole(off))])));
                    want.extend(s.zones(lang));
                }
                for z in &s.zones {
                    values.push(json!({"step": i + 1, "from": z.from.round(), "to": z.to.round(), "at": z.step.round(), "count": z.n, "off": off}));
                }
                continue;
            }
            // each step of the row once, that of the most bars first
            let mut told: Vec<(i64, i64)> = Vec::new();
            for r in &s.rows {
                let Some(step) = r.step else { continue };
                let k = ((r.diameter * 10.0).round() as i64, step.round() as i64);
                if told.contains(&k) {
                    continue;
                }
                told.push(k);
                let off = step_off(step);
                let mut row = format!("{}, ⌀{}: {}", s.title(lang), thick(r.diameter, lang), put(lang, "off", &[("s", &whole(step)), ("p", &elsewhere(step, r.steps, lang)), ("o", &whole(off))]));
                if r.steps.is_none() && r.count > 10 {
                    row += &format!("; {}", put(lang, "ten", &[("t", &whole(step * 10.0))]));
                }
                want.push(row);
                values.push(json!({"step": i + 1, "diameter": r1(r.diameter), "at": step.round(), "steps": r.steps.map(|x| [x.0.round(), x.1.round()]), "off": off}));
            }
        }
        add("spacing", "c_spacing_how", Some(TABLE), want, values);
        // ---- the concrete over the bars
        let thin = self.plate.unwrap_or_else(|| self.size.iter().take(2).copied().fold(f64::INFINITY, f64::min));
        let covers: Vec<(&str, f64, f64, Option<f64>)> = self.cover.iter().map(|(k, c)| { let (a, b) = cover_off(*c, thin); (*k, *c, a, b) }).collect();
        add("cover", "c_cover_how", Some(TABLE), covers.iter().map(|(k, c, a, b)| {
            let said = match b { Some(b) => put(lang, "cover_off", &[("s", &whole(*c)), ("a", &whole(*a)), ("b", &whole(*b))]), None => put(lang, "cover_least", &[("s", &whole(*c))]) };
            format!("{}: {said}", word(lang, &format!("cover_{k}")))
        }).collect(), covers.iter().map(|(k, c, a, b)| json!({"face": k, "cover": c.round(), "least": a.round(), "most": b.map(f64::round)})).collect());
        // ---- the laps
        let laps: Vec<(&str, f64, f64)> = self.laps.iter().map(|(d, l)| ("lap", *d, *l)).chain(self.below.iter().map(|o| ("lap_below", o.diameter, o.least))).collect();
        let least = |l: f64| (l * 0.95).ceil();
        add("laps", "c_laps_how", Some(TABLE), laps.iter().map(|(k, d, l)| put(lang, k, &[("d", &thick(*d, lang)), ("l", &whole(*l)), ("a", &whole(least(*l)))])).collect(),
            laps.iter().map(|(k, d, l)| json!({"with": if *k == "lap" { "one another" } else { "starters" }, "diameter": r1(*d), "lap": l.round(), "least": least(*l)})).collect());
        // ---- what holds them
        let mut want = Vec::new();
        if self.chairs > 0 {
            want.push(put(lang, "chairs_n", &[("n", &self.chairs.to_string()), ("h", &self.chair_high.map_or(String::new(), |h| put(lang, "chair_high", &[("h", &whole(h))])))]));
        }
        want.push(put(lang, "spacers_n", &[("n", &self.spacers.to_string())]));
        add("props", if self.chairs > 0 { "c_props_how" } else { "c_spacers_how" }, None, want, vec![json!({"chairs": self.chairs, "high": self.chair_high.map(f64::round), "spacers": self.spacers})]);
        // ---- what stands out of it, and what is cast in
        // of what goes down into a foundation it is told how deep
        let stands = matches!(self.kind, "column" | "wall" | "pile");
        let want = self.out.iter().map(|o| put(lang, if stands { "out_n" } else { "deep_n" }, &[("d", &thick(o.diameter, lang)), ("n", &o.count.to_string()), ("f", &far(o)), ("i", &whole(o.deep))])).chain(self.embeds.iter().map(|(m, n)| format!("{m}: {}", put(lang, "pcs", &[("n", &n.to_string())])))).collect();
        let values = self.out.iter().map(|o| json!({"diameter": r1(o.diameter), "count": o.count, "in": o.deep.round(), "out": [o.least.round(), o.most.round()]})).chain(self.embeds.iter().map(|(m, n)| json!({"mark": m, "count": n}))).collect();
        add("through", "c_through_how", None, want, values);
        add("clean", "c_clean_how", Some(CLEAN), vec![put(lang, "knots", &[("n", &self.knots.to_string())])], vec![json!({"knots": self.knots})]);
        out
    }

    /// Whether a mistake in its nets is one of every second bar of a way, and not of one bar.
    fn net(&self) -> bool {
        !matches!(self.kind, "beam" | "member" | "grade" | "column" | "pile")
    }

    pub fn json(&self, lang: &str) -> J {
        let mut o = json!({
            "mark": self.mark, "kind": self.kind, "title": self.title(lang), "names": self.names, "storey": self.storey, "guids": self.guids,
            "concrete": self.concrete, "volume": (self.volume * 1000.0).round() / 1000.0, "size": self.size.iter().map(|x| x.round()).collect::<Vec<_>>(),
            "box": self.cube.map(|p| p.map(|x| (x * 1000.0).round() / 1000.0)), "bars": self.count, "mass": (self.mass * 10.0).round() / 10.0,
        });
        if let Some(m) = &self.same_mark { o["same_mark"] = json!({"mark": m, "text": put(lang, "same_mark", &[("m", m)])}); }
        o
    }

    pub fn steps_json(&self, lang: &str) -> J {
        json!(self.steps.iter().enumerate().map(|(i, s)| {
            let (text, take) = self.step_text(i, lang);
            let mut o = json!({"n": i + 1, "what": s.what, "title": s.title(lang), "text": text, "lines": take, "count": s.count, "guids": s.guids()});
            if let Some(w) = s.way { o["way"] = json!(w); }
            if !s.rows.is_empty() { o["take"] = json!(s.rows.iter().map(Row::json).collect::<Vec<_>>()); }
            if !s.zones.is_empty() {
                o["zones"] = json!(s.zones.iter().map(|z| json!({"from": z.from.round(), "to": z.to.round(), "step": z.step.round(), "steps": z.of.map(|x| [x.0.round(), x.1.round()]), "count": z.n})).collect::<Vec<_>>());
            }
            if let Some(z) = s.zero { o["zero"] = json!(z.map(|x| (x * 1000.0).round() / 1000.0)); }
            if let Some(h) = s.high { o["high"] = json!(h.round()); }
            if s.faces > 1 { o["faces"] = json!(s.faces); }
            o
        }).collect::<Vec<_>>())
    }
}

fn unit(s: String, lang: &str) -> String {
    format!("{s} {}", match tongue(lang) { "ru" => "мм", "zh" => "毫米", "th" => "มม.", _ => "mm" })
}

/// A mistake in words, as it is told of all kinds of parts.
pub(crate) fn mistake_word(what: &str, lang: &str) -> String {
    let known = word(lang, match what { "ties" => "sparse", "bottom" => "k_bottom", "top" => "k_top", m @ ("bar" | "trodden" | "concrete" | "pile") => m, _ => "" });
    if known.is_empty() { what.to_string() } else { known.to_string() }
}

impl Danger {
    fn told(&self, key: &str, lang: &str) -> String {
        // the word of a mistake that is not known is said as it is
        let known = word(lang, match (self.mistake.as_str(), self.net) { ("ties", _) => "sparse", ("bottom", false) => "bottom_one", ("top", false) => "top_one", (m @ ("bar" | "bottom" | "top" | "trodden" | "concrete" | "pile"), _) => m, _ => "" });
        put(lang, key, &[("m", if known.is_empty() { &self.mistake } else { known }), ("c", &decimal(self.carries, 2, lang))])
    }

    pub fn text(&self, lang: &str) -> String {
        self.told(if !self.watch { "forgives" } else if self.carries < 1.0 { "falls" } else { "stands" }, lang)
    }

    /// What the mistake leaves, whether it is among those that are to be looked at twice or not.
    pub fn price(&self, lang: &str) -> String {
        self.told(if self.carries < 1.0 { "leaves_not" } else { "leaves" }, lang)
    }

    pub fn price_json(&self, lang: &str) -> J {
        json!({"mistake": self.mistake, "carries": self.carries, "text": self.price(lang)})
    }

    /// Whether a look at this check would find the mistake.
    pub fn found_by(&self, check: &str) -> bool {
        finds(check).contains(&self.mistake.as_str())
    }

    pub fn json(&self, lang: &str) -> J {
        json!({"mistake": self.mistake, "carries": self.carries, "watch": self.watch, "text": self.text(lang)})
    }
}

// ------------------------------------------------------------------------------------------ the reply

/// What is known besides the model: the answers beside it, and what the calculation says of mistakes.
#[derive(Default)]
pub(crate) struct Known {
    pub answers: Vec<Answer>,
    /// `same`, `changed` since the calculation, `other` house, `unread`: the file is damaged; or nothing: there is none.
    pub strength: Option<&'static str>,
    pub mistakes: Vec<(bool, Mistake)>,
    /// What every mistake leaves of every element, where the calculation says it.
    pub left: Vec<Mistake>,
    /// The bars that the file has not, though the house has them (`beside::bars_left_out`).
    pub without: Option<J>,
}

/// How an element stands: how many of its checks are right, wrong, or were answered when the model wanted something else.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tally {
    pub all: usize,
    pub ok: usize,
    pub wrong: usize,
    pub old: usize,
}

impl Tally {
    fn json(self) -> J {
        json!({"all": self.all, "ok": self.ok, "wrong": self.wrong, "old": self.old, "left": self.all - self.ok - self.wrong - self.old})
    }
}

/// What an answer says now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum State {
    Ok,
    Wrong,
    /// The model wants something else than when it was answered.
    Old,
}

impl Known {
    /// The last answer to a check of an element.
    pub fn answer(&self, e: &Elem, c: &Check) -> Option<(&Answer, State)> {
        let a = self.answers.iter().rev().find(|a| a.what == c.what && a.note.guids.iter().any(|g| e.guids.contains(g)))?;
        let state = if a.stamp != c.stamp() { State::Old } else if a.note.status == "resolved" { State::Ok } else { State::Wrong };
        Some((a, state))
    }

    /// What each mistake in the element leaves of it, the worst first; of a beam of several bodies the least of them.
    pub fn prices(&self, e: &Elem) -> Vec<Danger> {
        let mut out: Vec<Danger> = Vec::new();
        for m in self.left.iter().filter(|m| e.guids.contains(&m.guid)) {
            match out.iter_mut().find(|d| d.mistake == m.what) {
                Some(d) => d.carries = d.carries.min(m.carries),
                None => out.push(Danger { mistake: m.what.clone(), carries: m.carries, watch: false, net: e.net() }),
            }
        }
        out.sort_by(|a, b| a.carries.total_cmp(&b.carries));
        out
    }

    pub fn dangers(&self, e: &Elem) -> Vec<Danger> {
        let net = e.net();
        self.mistakes.iter().filter(|(_, m)| e.guids.contains(&m.guid)).map(|(watch, m)| Danger { mistake: m.what.clone(), carries: m.carries, watch: *watch, net }).collect()
    }

    pub fn tally(&self, e: &Elem, checks: &[Check]) -> Tally {
        checks.iter().fold(Tally { all: checks.len(), ..Tally::default() }, |t, c| match self.answer(e, c).map(|a| a.1) {
            Some(State::Ok) => Tally { ok: t.ok + 1, ..t },
            Some(State::Wrong) => Tally { wrong: t.wrong + 1, ..t },
            Some(State::Old) => Tally { old: t.old + 1, ..t },
            None => t,
        })
    }
}

pub(crate) fn lang_of(v: &J) -> &str {
    v.get("lang").and_then(J::as_str).unwrap_or("en")
}

/// The element that a GlobalId is of: one of its bodies, or a bar in it.
pub(crate) fn of<'a>(all: &'a [Elem], guid: &str) -> Result<(usize, &'a Elem), ApiErr> {
    let has = |l: &[String]| l.iter().any(|g| g == guid);
    all.iter().enumerate().find(|(_, e)| has(&e.guids)).or_else(|| all.iter().enumerate().find(|(_, e)| has(&e.bars) || has(&e.embed_guids)))
        .ok_or_else(|| Refusal::new("not_found", "no_rebar_here", "this element has no bars in the model").param("guid").into())
}

/// `site`: the elements in the order that they are built, or with `guid` the steps and the checks of one.
pub(crate) fn reply(site: &Site, v: &J, known: &Known) -> Result<J, ApiErr> {
    let (lang, all) = (site.lang, &site.elems);
    if let Some(g) = v.get("guid").filter(|g| !g.is_null()) {
        let g = g.as_str().ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", "\"guid\" is the GlobalId of an element or of a bar").param("guid")))?;
        let (i, e) = of(all, g)?;
        let (checks, dangers, prices) = (e.checks(lang), known.dangers(e), known.prices(e));
        let mut o = e.json(lang);
        o["n"] = json!(i + 1);
        o["of"] = json!(all.len());
        o["steps"] = e.steps_json(lang);
        o["tally"] = known.tally(e, &checks).json();
        o["checks"] = json!(checks.iter().map(|c| {
            let mut o = json!({"what": c.what, "title": c.title, "want": c.want, "how": c.how, "values": c.values});
            if let Some(by) = c.by { o["by"] = json!(word(lang, by)); }
            // where a look here finds a mistake that the house does not forgive
            if dangers.iter().any(|d| d.watch && d.found_by(c.what)) { o["twice"] = json!(true); }
            // what it costs when this look is left out
            if let Some(d) = prices.iter().find(|d| d.found_by(c.what)) { o["price"] = d.price_json(lang); }
            if let Some((a, state)) = known.answer(e, c) {
                let n = &a.note;
                o["answer"] = json!({"state": match state { State::Ok => "ok", State::Wrong => "wrong", State::Old => "old" }, "note": n.guid, "n": a.n, "date": n.date, "author": n.author, "photos": n.photos.len(), "voice": n.documents.len()});
            }
            o
        }).collect::<Vec<_>>());
        if !dangers.is_empty() { o["danger"] = json!(dangers.iter().map(|d| d.json(lang)).collect::<Vec<_>>()); }
        if !prices.is_empty() { o["mistakes"] = json!(prices.iter().map(|d| d.price_json(lang)).collect::<Vec<_>>()); }
        if let Some(s) = known.strength { o["strength"] = json!(s); }
        if let Some(w) = &known.without { o["without"] = w.clone(); }
        return Ok(o);
    }
    let mut total = Tally::default();
    let elements: Vec<J> = all.iter().enumerate().map(|(i, e)| {
        let checks = e.checks(lang);
        let t = known.tally(e, &checks);
        total = Tally { all: total.all + t.all, ok: total.ok + t.ok, wrong: total.wrong + t.wrong, old: total.old + t.old };
        let mut o = e.json(lang);
        o["n"] = json!(i + 1);
        o["steps"] = json!(e.steps.len());
        o["tally"] = t.json();
        let d = known.dangers(e);
        if !d.is_empty() { o["danger"] = json!(d.iter().map(|d| d.json(lang)).collect::<Vec<_>>()); }
        if let Some(p) = known.prices(e).first() { o["least"] = json!(p.carries); }
        o
    }).collect();
    let mut o = json!({"count": elements.len(), "elements": elements, "tally": total.json()});
    if !site.loose.is_empty() { o["loose"] = json!({"count": site.loose.len(), "guids": site.loose}); }
    if let Some(s) = known.strength { o["strength"] = json!(s); }
    if let Some(w) = &known.without { o["without"] = w.clone(); }
    Ok(o)
}

/// What somebody has written into the note of an answer, without what the model wants.
pub(crate) fn said<'n>(text: &'n str, c: &Check) -> Option<&'n str> {
    let want = c.want.join("\n");
    let own = text.trim().strip_suffix(want.as_str()).unwrap_or_else(|| text.rsplit_once("\n\n").map_or(text, |t| t.0));
    Some(own.trim()).filter(|t| !t.is_empty())
}

/// What an element, or its step `i` with those before it, is drawn by: a request of `view`.
pub(crate) fn drawn(e: &Elem, i: Option<usize>, size: [u32; 2]) -> J {
    let mut q = json!({"size": size, "camera": {"preset": "iso_sw"}, "want": ["png"], "dim_others": false, "legend": false, "axes": false, "openings": true});
    let mut only = e.guids.clone();
    match i {
        None => {
            only.extend(e.bars.iter().chain(&e.embed_guids).cloned());
            q["color_by"] = json!("rebar:face");
        }
        Some(i) => {
            let before: Vec<String> = e.steps[..i].iter().flat_map(Step::guids).collect();
            let now = e.steps[i].guids();
            only.extend(before.iter().chain(&now).cloned());
            q["color_by"] = json!("none");
            q["highlight"] = json!([{"guids": before, "color": "#78909c"}, {"guids": now, "color": "#d84315"}]);
        }
    }
    q["filter"] = json!({"isolate_guids": only, "pale_guids": e.guids});
    q
}

/// The end of a beam that its stirrups are measured from, on the picture of their step.
pub(crate) fn marked(e: &Elem, i: Option<usize>) -> Option<crate::layer::Layer> {
    let at = e.steps[i?].zero?;
    let high = 0.08 * e.size.last().copied().unwrap_or(0.0) / 1000.0;
    let over = [at[0], at[1], at[2] + high];
    let mut l = crate::layer::Layer::default();
    l.arrow(over, at, [0xD8, 0x43, 0x15]);
    l.labels.push(crate::layer::Label { at: over, text: "0".into(), weight: 1.0, data: J::Null });
    Some(l)
}

/// The note that an answer to a check becomes: its title, its text and its label.
pub(crate) fn written(e: &Elem, c: &Check, right: bool, said: &str, lang: &str) -> J {
    let state = word(lang, if right { "r_right" } else { "r_wrong" });
    let mut text = c.want.join("\n");
    if !said.trim().is_empty() {
        text = format!("{}\n\n{text}", said.trim());
    }
    json!({"title": format!("{}. {}: {}", e.title(lang), c.title, state.to_lowercase()), "text": text, "labels": [c.label()], "status": if right { "resolved" } else { "open" }})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_there_in_four_languages_with_the_same_places() {
        let places = |s: &str| { let mut p: Vec<String> = s.split('{').skip(1).filter_map(|x| x.split_once('}')).map(|x| x.0.to_string()).collect(); p.sort(); p };
        for (key, words) in WORDS {
            for w in words {
                assert!(!w.is_empty(), "{key}");
                assert_eq!(places(w), places(words[0]), "{key}: {w}");
            }
            assert_eq!(WORDS.iter().filter(|o| o.0 == *key).count(), 1, "{key} is there once");
        }
    }

    /// Table 5.10 of SP 70.13330.2012, line by line.
    #[test]
    fn how_far_a_bar_may_be_from_its_place() {
        assert_eq!([100.0, 150.0, 200.0, 300.0].map(step_off), [25.0, 37.0, 50.0, 50.0]);
        assert_eq!([300.0, 500.0, 800.0].map(hoop_off), [12.0, 20.0, 25.0]);
        assert_eq!([100.0, 160.0, 250.0].map(|t| cover_off(15.0, t)), [(15.0, Some(19.0)), (15.0, Some(20.0)), (15.0, None)]);
        assert_eq!([100.0, 200.0, 300.0, 301.0].map(|t| cover_off(20.0, t)), [(17.0, Some(24.0)), (17.0, Some(28.0)), (17.0, Some(30.0)), (15.0, Some(35.0))]);
        assert_eq!([100.0, 120.0, 250.0, 400.0].map(|t| cover_off(25.0, t)), [(20.0, Some(29.0)), (20.0, Some(33.0)), (20.0, Some(35.0)), (20.0, Some(40.0))]);
    }

    #[test]
    fn what_somebody_has_written_is_told_without_the_numbers() {
        let c = Check { what: "count", title: String::new(), want: vec!["a: 3".into(), "b: 4".into()], how: String::new(), by: None, values: json!([3, 4]) };
        assert_eq!(said("Two are missing\n\na: 3\nb: 4", &c), Some("Two are missing"));
        assert_eq!(said("a: 3\nb: 4", &c), None);
        // the numbers of an answer from before the change go too
        assert_eq!(said("Two are missing\n\na: 2", &c), Some("Two are missing"));
    }
}
