// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A set of sheets: the general data first, then the plans of the storeys from the lowest up, then the schedules of the
//! reinforcement, numbered through (ГОСТ Р 21.101-2026, 4.2.3 to 4.2.5 and 4.3).
//!
//! One file is one sheet: the building at 1:1 in millimetres, the frame and the letters at the scale of the sheet. A sheet
//! is an A3, or larger where the building does not go on it; the scale is the largest at which it does. Nothing on a sheet
//! is made up: what the model and the person have not said is an empty graph and a finding.

use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::concrete;
use super::embeds::{self, Embeds};
use super::form::{self, Paper};
use super::forms::{self, Form};
use super::nodes;
use super::own::Own;
use super::pen::{Sheet, Side, TITLE};
use super::place::{Box4, Corner, Free, P2};
use super::ready::Ready;
use super::scheme::{self, Scheme};
use super::table::{flow, Cell, Put, Table, BESIDE, OVER};
use crate::plan_sheet::Plan;
use crate::refusal::Refusal;
use crate::view::ApiErr;

const WORDS: &[(&str, [&str; 4])] = &[
    ("general", ["General data", "Общие данные", "总说明", "Datos generales"]),
    ("begins", ["(beginning)", "(начало)", "（一）", "(inicio)"]),
    ("goes", ["(continued)", "(продолжение)", "（续）", "(continuación)"]),
    ("ends", ["(end)", "(окончание)", "（完）", "(fin)"]),
    ("sheets", ["Sheets of the set", "Ведомость рабочих чертежей основного комплекта", "图纸目录", "Relación de planos"]),
    ("documents", ["Documents of the set", "Ведомость документов основного комплекта рабочих чертежей", "图纸文件目录", "Relación de documentos"]),
    ("others", ["Documents referred to and attached", "Ведомость ссылочных и прилагаемых документов", "引用及附属文件目录", "Documentos de referencia y anexos"]),
    ("referred", ["Documents referred to", "Ссылочные документы", "引用文件", "Documentos de referencia"]),
    ("attached", ["Attached documents", "Прилагаемые документы", "附属文件", "Documentos anexos"]),
    ("notes", ["General notes", "Общие указания", "一般说明", "Notas generales"]),
    ("zero", ["Level 0.000 is {z} m above the sea.", "За отметку 0,000 принята абсолютная отметка {z}.", "±0.000 相当于绝对标高 {z}。", "El nivel 0.000 corresponde a la cota absoluta {z} m."]),
    ("units", ["Dimensions are in millimetres, levels in metres.", "Размеры даны в миллиметрах, отметки в метрах.", "尺寸以毫米计，标高以米计。", "Dimensiones en milímetros, niveles en metros."]),
    ("bitumen", ["The parts of the columns in the ground are coated with bitumen.", "Части колонн, которые будут в земле, обмазать битумом.", "埋入土中的柱段应涂沥青。", "Las partes de las columnas dentro del terreno se recubren con asfalto."]),
    ("chairs", ["The upper bars of the slabs lie on chairs. Nobody walks on them.", "Верхнюю арматуру плит укладывать на подставки. По ней не ходить.", "板的上部钢筋应放在马凳上，禁止踩踏。", "Las varillas superiores de las losas se apoyan en silletas. No se camina sobre ellas."]),
    ("unproved", ["THE STRENGTH IS NOT CHECKED", "ПРОЧНОСТЬ НЕ ПРОВЕРЕНА", "强度未经验算", "RESISTENCIA SIN VERIFICAR"]),
    ("since", [
        "The sizes, the concrete or the bars were changed in SikkatuCAD: {names}. Nobody has calculated the strength since. Do not build from this sheet until it is calculated.",
        "Размеры, бетон или арматура изменены в SikkatuCAD: {names}. После этого прочность никто не считал. Не строить по этому листу, пока её не посчитают.",
        "尺寸、混凝土或钢筋已在 SikkatuCAD 中修改：{names}。此后未验算强度。验算之前不得按本图施工。",
        "Las medidas, el concreto o las varillas se cambiaron en SikkatuCAD: {names}. Desde entonces nadie ha calculado la resistencia. No construir con esta hoja hasta que se calcule.",
    ]),
    ("more", ["and {n} more", "и ещё {n}", "等另外 {n} 个", "y {n} más"]),
];

fn word(lang: &str, key: &str) -> &'static str {
    let i = ["en", "ru", "zh", "es"].iter().position(|l| *l == form::tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

/// The standards that the program names itself, as their title pages have them.
const STANDARDS: &[(&str, &str)] = &[
    ("ГОСТ 34028-2016", "Прокат арматурный для железобетонных конструкций. Технические условия"),
    ("ГОСТ 14098-2014", "Соединения сварные арматуры и закладных изделий железобетонных конструкций. Типы, конструкции и размеры"),
    ("ГОСТ 19903-2015", "Прокат листовой горячекатаный. Сортамент"),
    ("ГОСТ 24379.1-2012", "Болты фундаментные. Конструкция и размеры"),
    ("ГОСТ Р 52544-2006", "Прокат арматурный свариваемый периодического профиля классов А500С и В500С для армирования железобетонных конструкций. Технические условия"),
];

/// What the model says of the building.
#[derive(Default)]
pub(crate) struct House {
    /// The storeys that a plan is made of, from the lowest up, each with its GlobalId.
    pub plans: Vec<(String, Plan)>,
    /// The reply of `rebar_schedule`, when there are bars.
    pub bars: Option<J>,
    /// The elements with bars as they are drawn.
    pub pieces: Vec<super::steel::Piece>,
    /// Where they stand.
    pub schemes: Vec<Scheme>,
    /// The formwork drawings.
    pub forms: Vec<Form>,
    /// What is cast into the concrete.
    pub embeds: Embeds,
    /// The details of where elements meet.
    pub nodes: Vec<nodes::Node>,
    pub object: String,
    pub building: String,
    /// The height of the zero of the building over the sea, metres.
    pub zero: Option<f64>,
    /// It is a house that SIKKATU has designed.
    pub sikkatu: bool,
    pub columns_in_ground: bool,
    pub slabs: bool,
    /// The elements whose strength nobody has reckoned since they were changed: GlobalId and name.
    pub unproved: Vec<(String, String)>,
    /// Sheets that another program has made.
    pub ready: Vec<Ready>,
    pub project: String,
    pub file: String,
}

/// A sheet that is finished, but for the work of a person on the one before it.
pub(crate) struct Made {
    pub doc: CadDocument,
    pub about: J,
    /// Graphs whose words are too long for their cells.
    pub tight: Vec<String>,
}

/// What is asked for.
pub(crate) struct Ask<'a> {
    v: &'a J,
    lang: String,
    documents: bool,
    code: String,
    own: Option<&'a Own>,
}

fn bad(reason: &'static str, key: &'static str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).param(key).into()
}

impl<'a> Ask<'a> {
    pub fn of(v: &'a J, house: &House, own: Option<&'a Own>) -> Result<Ask<'a>, ApiErr> {
        let lang = v.get("lang").and_then(J::as_str).unwrap_or("ru").to_string();
        let said = |key: &str| v["stamp"].get(key).and_then(J::as_str).unwrap_or("").trim().to_string();
        // the designation of a set: the code of the project and the mark of the set
        let mut code = said("designation");
        if code.is_empty() && !said("code").is_empty() {
            let mark = Some(said("mark")).filter(|m| !m.is_empty()).unwrap_or_else(|| mark(v, house).into());
            code = format!("{}-{mark}", said("code"));
        }
        Ok(Ask { v, lang, documents: v.get("documents").and_then(J::as_bool).unwrap_or(false), code, own })
    }

    fn wants(&self, what: &str) -> bool {
        self.v.get("what").and_then(J::as_array).is_none_or(|a| a.iter().any(|x| x == what))
    }

    /// The size of the title block.
    fn block(&self) -> P2 {
        self.own.map_or_else(|| form::size("3"), Own::size)
    }

    /// The part of a paper that views and tables may stand on: the frame without the title block.
    fn free(&self, paper: &Paper, warned: bool) -> (Free, Box4) {
        let f = paper.frame();
        let b = self.block();
        let mut free = Free::new([f[0] + BESIDE, f[1] + BESIDE, f[2] - BESIDE, f[3] - BESIDE]);
        let customer = if self.v["stamp"]["customer"].as_str().is_some_and(|s| !s.trim().is_empty()) && self.own.is_none() { 10.0 } else { 0.0 };
        let top = f[1] + b[1] + customer;
        free.take(&[f[2] - b[0] - BESIDE, f[1], f[2], top + BESIDE]);
        // the warning stands over the title block, where nobody overlooks it
        let warning = [f[2] - b[0], top + 3.0, f[2] - BESIDE, top + 3.0 + WARNING];
        if warned {
            free.take(&[warning[0] - BESIDE, warning[1], f[2], warning[3] + 3.0]);
        }
        (free, warning)
    }
}

/// How high the warning is that the strength is not checked.
const WARNING: f64 = 22.0;

/// The mark of a set by what is in it (ГОСТ Р 21.101-2026, table В.1).
fn mark(v: &J, house: &House) -> &'static str {
    let wants = |what: &str| v.get("what").and_then(J::as_array).is_none_or(|a| a.iter().any(|x| x == what));
    let (plans, bars) = (wants("plans") && !house.plans.is_empty(), (wants("bars") || wants("steel")) && house.bars.is_some() || !house.schemes.is_empty() || !house.forms.is_empty() || !house.embeds.kinds.is_empty() || !house.ready.is_empty());
    match (plans, bars) {
        (false, true) => "КЖ",
        (true, true) => "АС",
        _ => "АР",
    }
}

/// A sheet that is planned: what stands where, before it is drawn.
struct Job<'a> {
    kind: &'static str,
    key: String,
    name: String,
    paper: Paper,
    k: f64,
    /// Tables of this sheet: which part of which one stands where.
    tables: Vec<(usize, Put)>,
    plan: Option<(usize, P2, Option<P2>)>,
    /// The sheet of elements with their bars that it is.
    steel: Option<usize>,
    /// The scheme or the formwork drawing that it is, and where its origin stands.
    scheme: Option<(usize, P2)>,
    warned: Vec<&'a str>,
}

/// All sheets of the set.
pub(crate) fn make(house: &mut House, ask: &Ask) -> Result<Vec<Made>, ApiErr> {
    let lang = ask.lang.as_str();
    let only: Vec<&str> = ask.v.get("storeys").and_then(J::as_array).into_iter().flatten().filter_map(J::as_str).collect();
    if let Some(s) = only.iter().find(|s| !house.plans.iter().any(|(g, p)| g == *s || p.name == **s)) {
        return Err(bad("param_bad_value", "storeys", format!("the model has no storey {s} with walls")));
    }
    let mut plans: Vec<Plan> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    if ask.wants("plans") {
        for (g, p) in std::mem::take(&mut house.plans) {
            if only.is_empty() || only.iter().any(|s| *s == g || *s == p.name) {
                plans.push(p);
                ids.push(g);
            }
        }
    }
    let marks = crate::plan_sheet::mark(&mut plans, lang);
    // the specifications name what is cast in by the drawings of this set
    if let Some(b) = house.bars.as_mut() {
        b["embeds"] = embeds::told(&house.embeds, &ask.code, lang);
    }
    // where the elements are drawn with their specifications the steel is told by their marks, and no bar is written twice
    let drawn = house.pieces.iter().any(|p| !p.idle);
    let marked = house.bars.as_ref().filter(|_| drawn).map(|v| concrete::by_marks(&house.pieces, v));
    let bars: Vec<Table> = match marked.as_ref().or(house.bars.as_ref()) {
        Some(v) if ask.wants("bars") => crate::bar_sheet::tables(v, lang).into_iter().filter(|(k, _)| *k != "cutting" && (*k != "spec" || !drawn)).map(|x| x.1).collect(),
        _ => Vec::new(),
    };
    let ready = std::mem::take(&mut house.ready);
    if plans.is_empty() && bars.is_empty() && !drawn && house.schemes.is_empty() && house.forms.is_empty() && house.embeds.kinds.is_empty() && house.nodes.is_empty() && ready.is_empty() {
        return Err(Refusal::bad("nothing_for_sheets", "the model has no storey with walls and no bars: there is nothing to make sheets of").into());
    }
    let house = &*house;

    // ---- the plans
    let mut jobs: Vec<Job> = Vec::new();
    let mut sides: Vec<Vec<Table>> = Vec::new();
    for (i, plan) in plans.iter().enumerate() {
        let shown: Vec<&str> = plan.bodies.iter().filter_map(|b| b.1.as_deref()).chain(plan.seen.iter().filter_map(|s| s.2.as_deref())).collect();
        let warned: Vec<&str> = house.unproved.iter().filter(|(g, _)| shown.contains(&g.as_str())).map(|x| x.1.as_str()).collect();
        let tables = crate::plan_sheet::tables(plan, &marks, lang);
        let (paper, k, put, at, north) = arrange(&|s| _ = crate::plan_sheet::draw(s, plan, lang, None), &plan.name, plan.north != [0.0, 0.0], &tables, "plan", ask, !warned.is_empty())?;
        jobs.push(Job { kind: "plan", key: format!("plan:{}", ids[i]), name: crate::plan_sheet::called(plan.level, lang), paper, k, tables: put, plan: Some((i, at, north)), steel: None, scheme: None, warned });
        sides.push(tables);
    }
    // ---- the sheets that are there already
    for (i, r) in ready.iter().enumerate() {
        jobs.push(Job { kind: "ready", key: format!("ready:{i}"), name: r.name.clone(), paper: r.stand.paper.clone(), k: r.stand.k, tables: Vec::new(), plan: None, steel: None, scheme: None, warned: Vec::new() });
    }
    let mut ready = ready.into_iter();
    // ---- where the elements stand
    let mut layouts: Vec<Vec<Table>> = Vec::new();
    for (i, v) in house.schemes.iter().enumerate() {
        let warned: Vec<&str> = house.unproved.iter().filter(|(g, _)| v.items.iter().any(|x| house.pieces[x.piece].guids.contains(g))).map(|x| x.1.as_str()).collect();
        let mut notes = scheme::notes(v, lang);
        if v.axes.is_empty() {
            notes.push(concrete::word(lang, "no_axes").into());
        }
        let notes = notes.into_iter().enumerate().map(|(i, t)| format!("{} {t}", i + 1)).collect::<Vec<_>>();
        let mut tables = vec![scheme::spec(v, &house.pieces, &|_| None, lang)];
        if !notes.is_empty() {
            tables.push(Table::notes(concrete::word(lang, "notes"), 120.0, notes));
        }
        let name = scheme::called(v, lang);
        let (paper, k, put, at, _) = arrange(&|s| _ = scheme::draw(s, v, &house.pieces, lang, &|_| Some(88)), &name, false, &tables, "scheme", ask, !warned.is_empty())?;
        jobs.push(Job { kind: "scheme", key: format!("scheme:{}:{}", v.what, v.level.map_or(String::new(), |z| format!("{z:.1}"))), name, paper, k, tables: put, plan: None, steel: None, scheme: Some((i, at)), warned });
        layouts.push(tables);
    }
    // ---- what the concrete is poured into
    let mut boards: Vec<Vec<Table>> = Vec::new();
    for (i, f) in house.forms.iter().enumerate() {
        let v = &f.scheme;
        let warned: Vec<&str> = house.unproved.iter().filter(|(g, _)| v.items.iter().any(|x| house.pieces[x.piece].guids.contains(g))).map(|x| x.1.as_str()).collect();
        let tables = forms::tables(f, &house.pieces, lang);
        let name = forms::called(f, lang);
        let (paper, k, put, at, _) = arrange(&|s| _ = forms::draw(s, f, &house.pieces, lang), &name, false, &tables, "scheme", ask, !warned.is_empty())?;
        jobs.push(Job { kind: "formwork", key: format!("formwork:{}:{}", v.what, v.level.map_or(String::new(), |z| format!("{z:.1}"))), name, paper, k, tables: put, plan: None, steel: None, scheme: Some((i, at)), warned });
        boards.push(tables);
    }
    let many = papers(ask)?;
    // ---- what is cast into it
    let cast: Vec<Table> = if house.embeds.kinds.is_empty() { Vec::new() } else { embeds::tables(&house.embeds, &ask.code, lang) };
    if !cast.is_empty() {
        for (n, (paper, put)) in spread(&cast, ask, &many, false)?.into_iter().enumerate() {
            jobs.push(Job { kind: "embeds", key: format!("embeds:{}", n + 1), name: format!("{}{}", embeds::word(lang, "title"), if n == 0 { String::new() } else { format!(" {}", word(lang, "goes")) }), paper, k: 1.0, tables: put.into_iter().map(|p| (p.table, p)).collect(), plan: None, steel: None, scheme: None, warned: Vec::new() });
        }
    }
    // ---- the elements with their bars
    let none = json!({});
    let schedule = house.bars.as_ref().unwrap_or(&none);
    let parts = concrete::parts(&house.pieces);
    let warned = |p: &concrete::Page| -> Vec<&str> { house.unproved.iter().filter(|(g, _)| p.parts.iter().any(|i| house.pieces[parts[*i].piece].guids.contains(g))).map(|x| x.1.as_str()).collect() };
    let careful = house.unproved.iter().any(|(g, _)| house.pieces.iter().any(|p| p.guids.contains(g)));
    let pages = concrete::pages(&house.pieces, &parts, schedule, lang, (asked_paper(ask)?, asked_scale(ask, "steel_scale")?), &|p| ask.free(p, careful).0).map_err(|mark| {
        ApiErr::from(Refusal::bad("sheet_too_small", format!("the drawing of {mark} does not go on this sheet at this scale")).param("steel_scale").details(json!({"mark": mark})))
    })?;
    let mut works: Vec<Vec<Table>> = Vec::new();
    for (n, p) in pages.iter().enumerate() {
        works.push(concrete::tables(&house.pieces, &parts, &p.parts, schedule, lang));
        let put = p.tables.iter().map(|(t, x)| (*t, Put { page: 0, table: x.table, at: x.at, rows: x.rows.clone(), part: x.part })).collect();
        jobs.push(Job { kind: "steel", key: format!("steel:{}", key_of(&house.pieces, &parts, p)), name: p.name.clone(), paper: p.paper.clone(), k: p.k, tables: put, plan: None, steel: Some(n), scheme: None, warned: warned(p) });
        // tables that have no room beside the views stand on sheets of their own
        if p.tables.is_empty() {
            for (m, (paper, put)) in spread(&works[n], ask, &many, careful)?.into_iter().enumerate() {
                jobs.push(Job { kind: "spec", key: format!("spec:{n}:{m}"), name: format!("{}. {}", p.name, concrete::word(lang, "spec")), paper, k: 1.0, tables: put.into_iter().map(|p| (p.table, p)).collect(), plan: None, steel: Some(n), scheme: None, warned: warned(p) });
            }
        }
    }
    // ---- where they meet
    let said = Table::notes(concrete::word(lang, "notes"), 100.0, nodes::notes(lang));
    let details = if house.nodes.is_empty() { Vec::new() } else {
        nodes::pages(&house.nodes, lang, &many, asked_scale(ask, "node_scale")?, [said.wide(), said.whole() + OVER], &|p| ask.free(p, careful).0).map_err(internal)?.ok_or_else(|| ApiErr::from(Refusal::bad("sheet_too_small", "a detail does not go on this sheet at this scale").param("node_scale")))?
    };
    for (n, p) in details.iter().enumerate() {
        jobs.push(Job { kind: "nodes", key: format!("nodes:{}", n + 1), name: nodes::called(p, lang), paper: p.paper.clone(), k: p.k, tables: Vec::new(), plan: None, steel: Some(n), scheme: None, warned: house.unproved.iter().map(|x| x.1.as_str()).collect() });
    }
    // ---- the schedules
    let everyone: Vec<&str> = house.unproved.iter().map(|x| x.1.as_str()).collect();
    if !bars.is_empty() {
        for (n, (paper, put)) in spread(&bars, ask, &many, !everyone.is_empty())?.into_iter().enumerate() {
            let mut names: Vec<&str> = put.iter().map(|p| bars[p.table].title.as_str()).collect();
            names.dedup();
            jobs.push(Job { kind: "bars", key: format!("bars:{}", n + 1), name: names.join(". "), paper, k: 1.0, tables: put.into_iter().map(|p| (p.table, p)).collect(), plan: None, steel: None, scheme: None, warned: everyone.clone() });
        }
    }
    // ---- the general data, first of all; how many sheets they take depends on how many there are
    let mut data: Vec<Table> = Vec::new();
    let mut first = Vec::new();
    if ask.wants("general") {
        let mut own = 1;
        for _ in 0..6 {
            let names: Vec<String> = general_names(own, lang).into_iter().chain(jobs.iter().map(|j| j.name.clone())).collect();
            data = general(house, ask, &names);
            first = spread(&data, ask, &many, !everyone.is_empty())?;
            if first.len() == own {
                break;
            }
            own = first.len();
        }
    }
    let names = general_names(first.len(), lang);
    let front = first.into_iter().enumerate().map(|(n, (paper, put))| Job { kind: "general", key: format!("general:{}", n + 1), name: names[n].clone(), paper, k: 1.0, tables: put.into_iter().map(|p| (p.table, p)).collect(), plan: None, steel: None, scheme: None, warned: everyone.clone() });
    let mut jobs: Vec<Job> = front.collect::<Vec<_>>().into_iter().chain(jobs).collect();
    let total = jobs.len();
    // ---- a plate with its anchors is a product: a document of its own behind the set, on the smallest sheet
    let mut made: Vec<(usize, Vec<Table>)> = Vec::new();
    for (i, e) in house.embeds.kinds.iter().enumerate() {
        let Some(m) = e.made.as_ref().filter(|_| e.drawn()) else { continue };
        let tables = embeds::sheet(e, m, lang);
        let paper = Paper::of("A4").ok_or_else(|| internal("no A4 in the file of the forms".into()))?;
        let free = ask.free(&paper, false).0;
        let mut found = None;
        for k in embeds::SCALES {
            let b = Sheet::measured(*k, |s| embeds::part(s, m, lang)).map_err(internal)?;
            if let Some((put, at, _)) = on(&free, [(b[2] - b[0]) / k, (b[3] - b[1]) / k], &tables, false) {
                found = Some((*k, put, [at[0] - b[0] / k, at[1] - b[3] / k]));
                break;
            }
        }
        let Some((k, put, at)) = found else {
            return Err(Refusal::bad("sheet_too_small", format!("the drawing of {} does not go on an A4", e.mark)).details(json!({"mark": e.mark})).into());
        };
        jobs.push(Job { kind: "product", key: format!("product:{}", e.mark), name: embeds::word(lang, "one").replace("{m}", &e.mark), paper, k, tables: put, plan: None, steel: None, scheme: Some((i, at)), warned: Vec::new() });
        made.push((i, tables));
    }
    // now the schemes can say on which sheet an element is
    let on = |piece: usize| {
        let page = pages.iter().position(|p| p.parts.iter().any(|i| parts[*i].piece == piece))?;
        jobs.iter().position(|j| j.kind == "steel" && j.steel == Some(page)).map(|n| n + 1)
    };
    let detail = |no: usize| {
        let page = details.iter().position(|p| p.at.iter().any(|x| x.0 + 1 == no))?;
        jobs.iter().position(|j| j.kind == "nodes" && j.steel == Some(page)).map(|n| n + 1)
    };
    for (t, v) in layouts.iter_mut().zip(&house.schemes) {
        t[0] = scheme::spec(v, &house.pieces, &on, lang);
    }

    // ---- drawn
    let base = form::graphs(&ask.v["stamp"], "3")?;
    let mut out = Vec::new();
    for (n, job) in jobs.iter().enumerate() {
        if job.kind == "ready" {
            let Some(r) = ready.next() else { continue };
            let mut about = r.about(n + 1, total);
            let mut g = base.clone();
            if !ask.code.is_empty() {
                g.insert("1".into(), if ask.documents { format!("{}.{}", ask.code, n + 1) } else { ask.code.clone() });
            }
            for (k, x) in [("documents", json!(ask.documents)), ("designation", json!(g.get("1"))), ("model", json!({"file": house.file, "project": house.project})), ("ask", asked(ask.v))] {
                about[k] = x;
            }
            let number = (!ask.documents && total > 1).then(|| (n + 1).to_string());
            let count = (ask.documents || n == 0).then(|| if ask.documents { "1".to_string() } else { total.to_string() });
            let (doc, other) = r.numbered(&g, number, count, lang).map_err(internal)?;
            about["other"] = json!(other);
            out.push(Made { doc, about, tight: Vec::new() });
            continue;
        }
        let mut s = Sheet::blank(job.k).map_err(internal)?;
        let tables: &[Table] = match job.kind {
            "general" => &data,
            "bars" => {
                crate::bar_sheet::dress(&mut s);
                &bars
            }
            "steel" | "spec" => job.steel.map_or(&[], |n| &works[n]),
            "scheme" => job.scheme.as_ref().map_or(&[], |n| &layouts[n.0]),
            "formwork" => job.scheme.as_ref().map_or(&[], |n| &boards[n.0]),
            "embeds" => &cast,
            "product" => job.scheme.as_ref().and_then(|n| made.iter().find(|m| m.0 == n.0)).map_or(&[], |m| &m.1),
            _ => job.plan.as_ref().map_or(&[], |p| &sides[p.0]),
        };
        let mut lie = json!({"corner": [job.paper.size[0] * job.k, 0.0], "shift": [0.0, 0.0], "view": [0.0, 0.0, -1.0, -1.0]});
        let mut shows = json!({});
        if let Some((i, at, north)) = &job.plan {
            let plan = &plans[*i];
            s.shift = [at[0] * job.k, at[1] * job.k];
            crate::plan_sheet::draw(&mut s, plan, lang, None);
            lie["shift"] = json!(s.shift);
            lie["view"] = json!(s.frame);
            if let Some(c) = north {
                s.on_paper([0.0, 0.0], |s| crate::plan_sheet::north(s, plan, lang, *c, 1.0));
            }
            shows = crate::plan_sheet::shown(plan);
        }
        if let (Some((i, at)), "product") = (&job.scheme, job.kind) {
            let e = &house.embeds.kinds[*i];
            s.shift = [at[0] * job.k, at[1] * job.k];
            if let Some(m) = &e.made {
                embeds::part(&mut s, m, lang);
            }
            lie["shift"] = json!(s.shift);
            lie["view"] = json!(s.frame);
            shows = json!({"marks": [e.mark]});
        } else if let Some((i, at)) = &job.scheme {
            s.shift = [at[0] * job.k, at[1] * job.k];
            let v = if job.kind == "formwork" { &house.forms[*i].scheme } else { &house.schemes[*i] };
            if job.kind == "formwork" { forms::draw(&mut s, &house.forms[*i], &house.pieces, lang) } else { scheme::draw(&mut s, v, &house.pieces, lang, &detail) };
            lie["shift"] = json!(s.shift);
            lie["view"] = json!(s.frame);
            let mut of: Vec<&str> = v.items.iter().map(|x| house.pieces[x.piece].mark.as_str()).collect();
            of.sort_unstable();
            of.dedup();
            shows = json!({"marks": of});
        }
        if let (Some(n), "steel") = (job.steel, job.kind) {
            crate::bar_sheet::dress(&mut s);
            s.layer(super::steel::BAR, 7, 80);
            lie["views"] = concrete::draw(&mut s, &house.pieces, &parts, &pages[n], lang);
            let of: Vec<&str> = pages[n].parts.iter().map(|i| house.pieces[parts[*i].piece].mark.as_str()).collect();
            shows = json!({"marks": of});
        }
        if let (Some(n), "nodes") = (job.steel, job.kind) {
            crate::bar_sheet::dress(&mut s);
            s.layer(super::steel::BAR, 7, 80);
            nodes::put(&mut s, &house.nodes, &details[n], lang);
            if n == 0 {
                if let Some(c) = ask.free(&job.paper, careful).0.corner(said.wide(), said.whole() + OVER, Corner::RightTop) {
                    s.on_paper([0.0, 0.0], |s| said.draw(s, [c[0], c[1] - OVER], 0..said.rows.len(), &said.title));
                }
            }
            shows = json!({"details": details[n].at.iter().map(|x| x.0 + 1).collect::<Vec<_>>()});
        }
        for (t, put) in &job.tables {
            let t = &tables[*t];
            let title = if put.part == 0 { t.title.clone() } else { format!("{} {}", t.title, word(lang, "goes")) };
            s.on_paper([0.0, 0.0], |s| t.draw(s, put.at, put.rows.clone(), &title));
        }
        // ---- the title block
        let mut g = base.clone();
        g.insert("4".into(), job.name.clone());
        g.insert("5".into(), job.name.clone());
        g.insert("26".into(), job.paper.name.clone());
        if !ask.code.is_empty() {
            g.insert("1".into(), if ask.documents { format!("{}.{}", ask.code, n + 1) } else { ask.code.clone() });
        }
        // the model speaks where the person has said nothing; what was left empty on purpose stays empty
        for (graph, key, from) in [("2", "object", house.object.as_str()), ("3", "building", house.building.as_str()), ("6", "stage", "Р")] {
            if ask.v["stamp"].get(key).is_none_or(J::is_null) && !from.is_empty() {
                g.insert(graph.into(), from.into());
            }
        }
        // a document of one sheet has no number, and only the first sheet says how many there are
        if !ask.documents && total > 1 {
            g.insert("7".into(), (n + 1).to_string());
        }
        if ask.documents || n == 0 {
            g.insert("8".into(), if ask.documents { "1".into() } else { total.to_string() });
        }
        if n > 0 {
            g.retain(|k, _| !k.starts_with('a'));
        }
        // a product has the form of products: its own designation, its mass and its scale
        let product = job.scheme.as_ref().filter(|_| job.kind == "product").map(|x| &house.embeds.kinds[x.0]);
        if let Some(e) = product {
            g.insert("1".into(), e.designation(&ask.code));
            g.insert("24".into(), if form::tongue(lang) == "ru" { format!("{:.2}", e.mass).replace('.', ",") } else { format!("{:.2}", e.mass) });
            g.insert("25".into(), format!("1:{}", job.k));
            g.insert("8".into(), "1".into());
            g.remove("7");
        }
        let stamp = if product.is_some() { "4" } else { "3" };
        let tight = match ask.own {
            None => form::draw(&mut s, &job.paper, [0.0, 0.0], stamp, &g, lang),
            Some(own) => {
                let f = job.paper.frame();
                s.on_paper([0.0, 0.0], |s| form::edge(s, &job.paper));
                own.draw(&mut s, [f[2] * job.k, f[1] * job.k], &g, &ask.v["stamp"]["fields"]).map_err(internal)?;
                Vec::new()
            }
        };
        if !job.warned.is_empty() {
            let (_, b) = ask.free(&job.paper, true);
            s.on_paper([0.0, 0.0], |s| warn(s, &b, &job.warned, lang));
        }
        let about = json!({
            "v": 1, "key": job.key, "kind": job.kind, "name": job.name, "no": if product.is_some() { 1 } else { n + 1 }, "total": if product.is_some() { 1 } else { total }, "documents": ask.documents || product.is_some(), "designation": g.get("1"),
            "paper": job.paper.name, "scale": job.k, "paper_at": [0.0, 0.0], "form": if ask.own.is_some() { "own" } else { stamp }, "lie": lie, "shows": shows,
            "model": {"file": house.file, "project": house.project}, "ask": asked(ask.v),
        });
        out.push(Made { doc: s.doc, about, tight });
    }
    Ok(out)
}

fn internal(m: String) -> ApiErr {
    ("internal".into(), m)
}

/// The request without what is only for this call.
fn asked(v: &J) -> J {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        for k in ["op", "session", "path", "file", "old", "ready", "dry", "pretty", "stamp_file"] {
            o.remove(k);
        }
    }
    v
}

fn general_names(n: usize, lang: &str) -> Vec<String> {
    let name = word(lang, "general");
    let part = |i: usize| if n == 1 { "" } else if i == 0 { word(lang, "begins") } else if i + 1 == n { word(lang, "ends") } else { word(lang, "goes") };
    (0..n).map(|i| format!("{name} {}", part(i)).trim_end().to_string()).collect()
}

/// The papers that a sheet of tables is tried on.
fn papers(ask: &Ask) -> Result<Vec<Paper>, ApiErr> {
    match asked_paper(ask)? {
        Some(p) => Ok(vec![p]),
        None => Ok(["A3", "A2", "A1"].iter().filter_map(|n| Paper::of(n)).collect()),
    }
}

/// `scale` of the plans and the schemes, `steel_scale` of the elements with their bars.
fn asked_scale(ask: &Ask, key: &'static str) -> Result<Option<f64>, ApiErr> {
    match ask.v.get(key) {
        None | Some(J::Null) => Ok(None),
        Some(x) => x.as_f64().filter(|x| (1.0..=1000.0).contains(x)).map(Some).ok_or_else(|| bad("param_out_of_range", key, format!("{key} must be from 1 to 1000, not {x}"))),
    }
}

/// What a sheet of elements is known by from one time to the next: its first element and which plan of it.
fn key_of(pieces: &[super::steel::Piece], parts: &[concrete::Part], p: &concrete::Page) -> String {
    let part = &parts[p.parts[0]];
    format!("{}:{}", pieces[part.piece].guids.first().map_or("", String::as_str), part.views[0])
}

fn asked_paper(ask: &Ask) -> Result<Option<Paper>, ApiErr> {
    match ask.v.get("paper").and_then(J::as_str).map(str::trim) {
        None | Some("" | "auto") => Ok(None),
        Some(name) => Paper::of(name).filter(|p| p.name != "A4").map(Some).ok_or_else(|| bad("no_such_paper", "paper", format!("a sheet of a set is an A3, A2, A1 or A0, not {name}"))),
    }
}

/// Tables on as many sheets as they take.
fn spread(tables: &[Table], ask: &Ask, papers: &[Paper], warned: bool) -> Result<Vec<(Paper, Vec<Put>)>, ApiErr> {
    for p in papers {
        let Some(put) = flow(tables, &ask.free(p, warned).0) else { continue };
        let pages = put.last().map_or(0, |p| p.page + 1);
        let mut out: Vec<(Paper, Vec<Put>)> = (0..pages).map(|_| (p.clone(), Vec::new())).collect();
        put.into_iter().for_each(|x| out[x.page].1.push(x));
        return Ok(out);
    }
    let paper = papers.last().map_or("A1", |p| p.name.as_str());
    Err(bad("sheet_too_small", "paper", format!("a table is wider than the sheet {paper}")))
}

/// A view of a storey with its tables on the smallest sheet and at the largest scale that have room for them. Where the
/// view is put (its origin on the paper), and the arrow to the north.
#[allow(clippy::type_complexity)]
fn arrange(draw: &dyn Fn(&mut Sheet), storey: &str, north: bool, tables: &[Table], kind: &str, ask: &Ask, warned: bool) -> Result<(Paper, f64, Vec<(usize, Put)>, P2, Option<P2>), ApiErr> {
    let scale = asked_scale(ask, "scale")?;
    let paper = asked_paper(ask)?;
    let mut tries = form::tries(kind);
    if let Some(s) = scale {
        tries = ["A3", "A2", "A1", "A0"].iter().filter_map(|n| Some((Paper::of(n)?, s))).collect();
    }
    if let Some(p) = &paper {
        let mut scales: Vec<f64> = tries.iter().map(|t| t.1).collect();
        scales.sort_by(f64::total_cmp);
        scales.dedup();
        tries = scales.into_iter().map(|s| (p.clone(), s)).collect();
    }
    let mut measured: Vec<(f64, Box4)> = Vec::new();
    for (paper, k) in tries {
        let b = match measured.iter().find(|m| m.0 == k) {
            Some(m) => m.1,
            None => {
                let b = Sheet::measured(k, draw).map_err(internal)?;
                measured.push((k, b));
                b
            }
        };
        let size = [(b[2] - b[0]) / k, (b[3] - b[1]) / k];
        let free = ask.free(&paper, warned).0;
        if let Some((put, at, north)) = on(&free, size, tables, north) {
            // from the upper left corner of the view to the origin of the plan
            return Ok((paper, k, put, [at[0] - b[0] / k, at[1] - b[3] / k], north));
        }
    }
    let paper = paper.map_or("A0".into(), |p| p.name);
    let msg = match scale {
        Some(s) => format!("the plan of {storey} does not go on a sheet {paper} at 1:{s}"),
        None => format!("the plan of {storey} does not go on a sheet {paper} at any scale"),
    };
    Err(Refusal::bad("sheet_too_small", msg).param("scale").details(json!({"storey": storey, "paper": paper})).into())
}

/// The arrow to the north with its letter.
const NORTH: P2 = [16.0, 24.0];

/// A view and its tables on one sheet: the tables at the right, the view in the middle of the rest; or the view first and the
/// tables, if need be in parts, in what it leaves.
fn on(page: &Free, view: P2, tables: &[Table], north: bool) -> Option<(Vec<(usize, Put)>, P2, Option<P2>)> {
    let arrow = |free: &Free| -> Option<Option<P2>> {
        if !north {
            return Some(None);
        }
        let c = free.corner(NORTH[0], NORTH[1], Corner::LeftTop)?;
        Some(Some([c[0] + NORTH[0] / 2.0, c[1] - NORTH[1] / 2.0]))
    };
    let whole = |free: &mut Free| -> Option<Vec<(usize, Put)>> {
        let mut out = Vec::new();
        for (i, t) in tables.iter().enumerate() {
            let (w, h) = (t.wide(), t.whole() + OVER);
            let c = free.corner(w, h, Corner::RightTop)?;
            free.take(&[c[0] - BESIDE, c[1] - h - BESIDE, c[0] + w, c[1]]);
            out.push((i, Put { page: 0, table: i, at: [c[0], c[1] - OVER], rows: 0..t.rows.len(), part: 0 }));
        }
        Some(out)
    };
    let stand = |free: &mut Free, at: P2| free.take(&[at[0] - BESIDE, at[1] - view[1] - BESIDE, at[0] + view[0] + BESIDE, at[1] + BESIDE]);
    let mut free = page.clone();
    if let Some(put) = whole(&mut free) {
        if let Some(at) = free.middle(view[0], view[1]) {
            stand(&mut free, at);
            if let Some(n) = arrow(&free) {
                return Some((put, at, n));
            }
        }
    }
    let mut free = page.clone();
    let at = free.corner(view[0], view[1], Corner::LeftTop)?;
    stand(&mut free, at);
    let (rest, n) = match arrow(&free)? {
        Some(c) => {
            free.take(&[c[0] - NORTH[0] / 2.0, c[1] - NORTH[1] / 2.0, c[0] + NORTH[0] / 2.0, c[1] + NORTH[1] / 2.0]);
            (free, Some(c))
        }
        None => (free, None),
    };
    let mut again = rest.clone();
    let put = match whole(&mut again) {
        Some(p) => p,
        None => flow(tables, &rest).filter(|p| p.iter().all(|x| x.page == 0))?.into_iter().map(|p| (p.table, p)).collect(),
    };
    Some((put, at, n))
}

/// The tables and the notes of the general data, in the order of the standard.
fn general(house: &House, ask: &Ask, names: &[String]) -> Vec<Table<'static>> {
    let lang = ask.lang.as_str();
    let tongue = form::tongue(lang);
    let heads = |no: &str| -> (Vec<(String, f64)>, f64, f64) {
        let t = &form::file()["tables"][no];
        let columns = t["columns"].as_array().into_iter().flatten().map(|c| (c[tongue].as_str().unwrap_or("").to_string(), c["width"].as_f64().unwrap_or(30.0)));
        (columns.collect(), t["head"].as_f64().unwrap_or(15.0), t["row"].as_f64().unwrap_or(8.0))
    };
    let empty = || Cell::Left(String::new());
    let mut out = Vec::new();
    // ---- the sheets; a set of documents has them by their designations
    if ask.documents {
        let (columns, head, row) = heads("2");
        let rows = names.iter().enumerate().map(|(i, n)| vec![Cell::Left(format!("{}.{}", ask.code, i + 1)), Cell::Left(n.clone()), empty()]).collect();
        out.push(Table::plain(format!("{} {}", word(lang, "documents"), ask.code).trim_end(), &columns, head, row, rows));
    } else {
        let (columns, head, row) = heads("1");
        let rows = names.iter().enumerate().map(|(i, n)| vec![Cell::Middle((i + 1).to_string()), Cell::Left(n.clone()), empty()]).collect();
        out.push(Table::plain(word(lang, "sheets"), &columns, head, row, rows));
    }
    // ---- other documents
    let given = |key: &str| -> Vec<[String; 3]> {
        ask.v.get(key).and_then(J::as_array).into_iter().flatten().map(|d| ["designation", "name", "note"].map(|k| d[k].as_str().unwrap_or("").trim().to_string())).collect()
    };
    let mut referred: Vec<[String; 3]> = Vec::new();
    let mut refer = |s: &str| {
        if !referred.iter().any(|r| r[0] == s) {
            referred.push([s.to_string(), STANDARDS.iter().find(|x| x.0 == s).map_or("", |x| x.1).to_string(), String::new()]);
        }
    };
    if let (Some(v), true) = (&house.bars, ask.wants("bars")) {
        v["steel"].as_array().into_iter().flatten().filter_map(|k| k["standard"].as_str()).for_each(&mut refer);
    }
    house.embeds.standards().into_iter().for_each(refer);
    referred.extend(given("references"));
    // the drawings of the products are documents of their own (ГОСТ 21.501-2018, 7.1.16)
    let mut attached: Vec<[String; 3]> = house.embeds.kinds.iter().filter(|k| k.drawn()).map(|k| { let [by, name] = k.named(&ask.code, lang); [by, name, String::new()] }).collect();
    attached.extend(given("attached"));
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    for (key, list) in [("referred", referred), ("attached", attached)] {
        if !list.is_empty() {
            rows.push(vec![empty(), Cell::Under(word(lang, key).into()), empty()]);
            rows.extend(list.into_iter().map(|r| r.map(Cell::Left).into_iter().collect::<Vec<_>>()));
        }
    }
    if !rows.is_empty() {
        let (columns, head, row) = heads("2");
        out.push(Table::plain(word(lang, "others"), &columns, head, row, rows));
    }
    // ---- the notes, numbered through
    let mut notes: Vec<String> = Vec::new();
    let zero = ask.v.get("zero").and_then(J::as_f64).or(house.zero);
    if let Some(z) = zero {
        let z = format!("{z:.3}");
        notes.push(word(lang, "zero").replace("{z}", &if tongue == "ru" { z.replace('.', ",") } else { z }));
    }
    notes.push(word(lang, "units").into());
    if house.sikkatu && house.columns_in_ground {
        notes.push(word(lang, "bitumen").into());
    }
    if house.sikkatu && house.slabs {
        notes.push(word(lang, "chairs").into());
    }
    notes.extend(ask.v.get("notes").and_then(J::as_array).into_iter().flatten().filter_map(J::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string));
    let notes = notes.into_iter().enumerate().map(|(i, t)| format!("{} {t}", i + 1)).collect();
    out.push(Table::notes(word(lang, "notes"), 185.0, notes));
    out
}

/// The warning that the strength of elements on this sheet is not checked, in a frame of its own.
fn warn(s: &mut Sheet, b: &Box4, names: &[&str], lang: &str) {
    const SOME: usize = 8;
    for (p, q) in [([b[0], b[1]], [b[2], b[1]]), ([b[2], b[1]], [b[2], b[3]]), ([b[2], b[3]], [b[0], b[3]]), ([b[0], b[3]], [b[0], b[1]])] {
        s.line_of(super::pen::FRAME, p, q, 100);
    }
    let mut said: Vec<&str> = names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()).collect();
    said.sort_unstable();
    said.dedup();
    let mut list = said.iter().take(SOME).copied().collect::<Vec<_>>().join(", ");
    if said.len() > SOME {
        list = format!("{list} {}", word(lang, "more").replace("{n}", &(said.len() - SOME).to_string()));
    }
    s.words_in(TITLE, &[b[0], b[3] - 8.0, b[2], b[3]], &[5.0, 3.5], word(lang, "unproved"), Side::Middle);
    s.words_in(TITLE, &[b[0] + 1.0, b[1] + 0.5, b[2] - 1.0, b[3] - 8.0], &[2.5, 1.8], &word(lang, "since").replace("{names}", &list), Side::Left);
}

/// What a sheet is called as a file.
pub(crate) fn file_name(about: &J) -> String {
    let code = about["designation"].as_str().unwrap_or("");
    let n = about["no"].as_u64().unwrap_or(1);
    let base = if code.is_empty() { format!("sheet-{n}") } else if about["documents"] == true { code.to_string() } else { format!("{code}-{n}") };
    base.chars().map(|c| if c.is_alphanumeric() || "._- ".contains(c) { c } else { '_' }).collect::<String>() + ".dxf"
}
