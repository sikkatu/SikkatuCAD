// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The results of the calculation of a house on its model (`results.rs` reads them): how much of its limit each part has
//! used, how the house goes down and bends, the forces along its columns and beams, and the moments of its slabs. The
//! model stays as it is; a picture is a layer over it (`layer.rs`).
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value as J};

use super::ifc_house::{between, edges_of, natural, r2, scale_rows, shade, up, House, Part, Picture, Words, BLUE, EDGE};
use super::*;
use crate::beside::{sum, together, G};
use crate::layer::{Label, Layer, Rgb};
use crate::raster::camera::V3;
use crate::refusal::Refusal;
use crate::results::{at_place, moved, Ask, Bar, Check, Force, Mistake, Mode, Peak, Results, Slab, FORCES, MISTAKES, MOMENTS};

const ORANGE: [Rgb; 5] = [[0xFD, 0xE0, 0xCF], [0xF9, 0xB1, 0x8A], [0xF4, 0x72, 0x30], [0xC9, 0x53, 0x1A], [0x8A, 0x35, 0x10]];
/// Neither side of a slab is stretched.
const NONE: Rgb = [0xEF, 0xEF, 0xEF];
/// Above zero and below it.
const WARM: Rgb = ORANGE[2];
const COLD: Rgb = [0x25, 0x7D, 0xE0];
/// A cell of a slab over its support, and the ground that what is inside a support fades into.
const HOLD: Rgb = [0xB9, 0xBE, 0xC3];
const GROUND: Rgb = [0xEE, 0xF1, 0xF5];
const WHITE: Rgb = [0xFF, 0xFF, 0xFF];
const DARK: Rgb = [0x14, 0x17, 0x1A];
/// So far the largest movement of a house is drawn, metres.
const FAR: f64 = 0.9;
/// Half the thickness of a bar that has moved, metres.
const THICK: f64 = 0.1;

/// What a picture says of its colours and numbers, by languages.
struct Said {
    used: &'static str,
    unchecked: &'static str,
    down: &'static str,
    sags: &'static str,
    lows: &'static str,
    bottom: &'static str,
    top: &'static str,
    press: &'static str,
    pull: &'static str,
    aside: &'static str,
    worst: &'static str,
    inside: &'static str,
    over: &'static str,
    left: &'static str,
    left_by: &'static str,
    unsaid: &'static str,
}

const SAID: [(&str, Said); 5] = [
    (
        "en",
        Said {
            used: "Used of the limit",
            unchecked: "Not checked yet",
            down: "Goes down (drawn larger: ×{})",
            sags: "The numbers: largest sag between supports",
            lows: "The numbers: how far it goes down",
            bottom: "bottom stretched",
            top: "top stretched",
            press: "compression",
            pull: "tension",
            aside: "Drawn on the side that is stretched",
            worst: "At worst for strength, over all combinations",
            inside: "Inside the supports: does not count",
            over: "Over the supports: does not count",
            left: "Loads that a part still carries after the worst mistake in it",
            left_by: "Loads that a part still carries. The mistake: {}",
            unsaid: "Not known",
        },
    ),
    (
        "ru",
        Said {
            used: "Занято от допустимого",
            unchecked: "Ещё не проверялось",
            down: "Опустится (увеличено в {} раз)",
            sags: "На подписях: наибольший прогиб между опорами",
            lows: "На подписях: на сколько опустится",
            bottom: "растянут низ",
            top: "растянут верх",
            press: "сжатие",
            pull: "растяжение",
            aside: "Отложено в растянутую сторону",
            worst: "Наихудшее для прочности, по всем сочетаниям",
            inside: "Внутри опор: не считается",
            over: "Над опорами: не считается",
            left: "Сколько нагрузок держит элемент после худшей ошибки в нём",
            left_by: "Сколько нагрузок держит элемент. Ошибка: {}",
            unsaid: "Неизвестно",
        },
    ),
    (
        "zh",
        Said {
            used: "已用限值",
            unchecked: "尚未校核",
            down: "下沉（放大 {} 倍）",
            sags: "数字：支座之间的最大挠度",
            lows: "数字：下沉量",
            bottom: "下侧受拉",
            top: "上侧受拉",
            press: "受压",
            pull: "受拉",
            aside: "画在受拉一侧",
            worst: "强度最不利值，所有组合",
            inside: "支座内部：不计入",
            over: "支座上方：不计入",
            left: "构件出现最不利失误后仍能承受的荷载倍数",
            left_by: "构件仍能承受的荷载倍数。失误：{}",
            unsaid: "未知",
        },
    ),
    (
        "es",
        Said {
            used: "Uso del límite",
            unchecked: "Aún sin revisar",
            down: "Baja (aumentado ×{})",
            sags: "Los números: mayor deflexión entre apoyos",
            lows: "Los números: cuánto baja",
            bottom: "tensión abajo",
            top: "tensión arriba",
            press: "compresión",
            pull: "tensión",
            aside: "Dibujado en el lado a tensión",
            worst: "Lo más desfavorable para la resistencia, todas las combinaciones",
            inside: "Dentro de los apoyos: no cuenta",
            over: "Sobre los apoyos: no cuenta",
            left: "Cargas que aún soporta cada elemento tras el peor error en él",
            left_by: "Cargas que aún soporta cada elemento. El error: {}",
            unsaid: "No se sabe",
        },
    ),
    (
        "th",
        Said {
            used: "ใช้ไปจากค่าที่ยอมให้",
            unchecked: "ยังไม่ได้ตรวจ",
            down: "ทรุดลง (ขยาย {} เท่า)",
            sags: "ตัวเลข: การแอ่นสูงสุดระหว่างจุดรองรับ",
            lows: "ตัวเลข: ระยะที่ทรุดลง",
            bottom: "ด้านล่างรับแรงดึง",
            top: "ด้านบนรับแรงดึง",
            press: "แรงอัด",
            pull: "แรงดึง",
            aside: "วาดไว้ด้านที่รับแรงดึง",
            worst: "ค่าวิกฤตสำหรับกำลัง จากทุกชุดน้ำหนัก",
            inside: "ภายในจุดรองรับ: ไม่นับ",
            over: "เหนือจุดรองรับ: ไม่นับ",
            left: "น้ำหนักบรรทุกที่ชิ้นส่วนยังรับได้หลังความผิดพลาดที่แย่ที่สุด",
            left_by: "น้ำหนักบรรทุกที่ชิ้นส่วนยังรับได้ ความผิดพลาด: {}",
            unsaid: "ไม่ทราบ",
        },
    ),
];

impl Words {
    fn said(&self) -> &'static Said {
        SAID.iter().find(|w| w.0 == self.lang).map_or(&SAID[0].1, |w| &w.1)
    }

    /// A moment, in kN·m.
    fn bend(&self, v: f64) -> String {
        if self.newtons { self.told(v, usize::from(v.abs() < 10.0), "кН·м", "kN·m") } else { self.told(v / G, if v.abs() < G { 2 } else { 1 }, "т·м", "t·m") }
    }

    /// A moment on a metre of a slab, in kN·m/m.
    fn strip(&self, v: f64) -> String {
        if self.newtons { self.told(v, 1, "кН·м/м", "kN·m/m") } else { self.told(v / G * 1000.0, 0, "кг·м/м", "kg·m/m") }
    }

    fn mm(&self, v: f64) -> String {
        self.told(v, 1, "мм", "mm")
    }
}

/// The key of a part of the house, as the file and a request have it.
fn key_of(house: &House, p: Part) -> String {
    match p {
        Part::Roof => "roof".into(),
        Part::Base => "base".into(),
        Part::Storey(i) => house.storeys[i].guid.clone(),
    }
}

/// A part of the frame in words: its class and name, its axes, and of a footing what it is.
fn told(house: &House, r: &Results, guid: &str) -> J {
    let mut out = house.told(guid);
    if let Some(m) = r.bars_of.as_ref().and_then(|c| c.marks.get(guid)) {
        out["mark"] = json!(m);
    }
    if let Some(p) = r.parts.get(guid) {
        out["axes"] = json!(p.axes);
        if out["name"].is_null() && !p.id.is_empty() {
            out["name"] = json!(p.id);
        }
    }
    if house.part_is(guid, "IfcFooting") {
        out["role"] = json!(if r.bars.iter().any(|b| b.on == guid) {
            "grade_beam"
        } else if r.slabs.iter().any(|s| s.on == guid) {
            "raft"
        } else {
            "cap"
        });
    }
    out
}

fn check_json(r: &Results, c: &Check) -> J {
    json!({"what": c.what, "name": r.name(&c.what), "value": c.value, "limit": c.limit, "unit": c.unit, "share": r3(c.share()), "span_mm": c.span_mm, "at": c.at, "combination": c.combination.map(|i| &r.combinations[i].id)})
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

struct Maker<'a> {
    house: House<'a>,
    r: &'a Results,
    ask: &'a Ask,
    words: Words,
    /// The key of the part of the house that is looked at.
    part: Option<String>,
    /// None: at worst for strength.
    factors: Option<Vec<f64>>,
    layer: Layer,
    items: Vec<J>,
}

impl Maker<'_> {
    fn shown(&self, guid: &str) -> bool {
        self.part.is_none() || self.r.parts.get(guid).and_then(|p| p.storey.as_ref()) == self.part.as_ref()
    }

    fn item(&mut self, v: J) -> u32 {
        self.items.push(v);
        self.items.len() as u32
    }

    fn label(&mut self, at: V3, text: String, weight: f64, guid: &str, mut data: J) {
        data["guid"] = json!(guid);
        data["axes"] = json!(self.r.parts.get(guid).and_then(|p| p.axes.as_ref()));
        data["id"] = json!(self.house.name(guid));
        data["class"] = json!(self.house.class(guid));
        self.layer.labels.push(Label { at, text, weight, data });
    }

    fn column(&self, guid: &str) -> bool {
        self.house.part_is(guid, "IfcColumn")
    }

    // ------------------------------------------------------------ how much of the limit is used

    /// The share of the limit of each part that has been compared with one: the largest of its checks.
    fn used(&mut self) -> serde_json::Map<String, J> {
        let mut values = serde_json::Map::new();
        for (g, p) in &self.r.parts {
            if !self.shown(g) || p.checks.is_empty() {
                continue;
            }
            values.insert(g.clone(), json!(r3(p.checks.iter().map(Check::share).fold(0.0, f64::max))));
            for c in &p.checks {
                if c.share() < 0.1 {
                    continue;
                }
                // a pile says it at its foot, a slab and a beam where they sag the most
                let (Some(at), Some(b)) = (c.at.or_else(|| self.house.bbox(g).map(|b| b.centre())), self.house.bbox(g)) else { continue };
                let at = if self.house.part_is(g, "IfcPile") { [at[0], at[1], b.lo[2]] } else { up(at, 0.15) };
                let text = self.words.share(c.share());
                self.label(at, text, c.share(), g, json!({"share": r3(c.share()), "what": c.what}));
            }
        }
        values
    }

    // ------------------------------------------------------------ what a mistake leaves

    /// What each part still carries after the mistake `what`, as the share of the loads in it: one is where it falls.
    fn left(&mut self, what: &str) -> serde_json::Map<String, J> {
        let r = self.r;
        let mut values = serde_json::Map::new();
        for (g, list) in &r.mistakes {
            let Some(m) = list.iter().find(|m| what == "all" || m.what == what).filter(|_| self.shown(g)) else { continue };
            values.insert(g.clone(), json!(1.0 / m.carries.max(0.01)));
            let Some(b) = self.house.bbox(g) else { continue };
            let text = self.words.number(m.carries, 2);
            self.label(up(b.centre(), 0.15), text, 1.0 / m.carries.max(0.01), g, json!({"carries": m.carries, "mistake": m.what}));
        }
        values
    }

    // ------------------------------------------------------------ how the house moves

    /// So far down goes the lowest place, and so many times larger it is drawn.
    fn shape(&mut self, calm: bool) -> (f64, f64) {
        let r = self.r;
        let factors = self.factors.clone().unwrap_or_default();
        let bars = r.bars.iter().flat_map(|b| (0..b.at.len()).map(|i| moved(&b.shift, &factors, i)));
        let all: Vec<V3> = r.slabs.iter().flat_map(|s| (0..s.points.len()).map(|i| moved(&s.shift, &factors, i))).chain(bars).collect();
        let most = all.iter().map(|m| -m[2]).fold(0.01, f64::max);
        // the largest movement is about a metre on the picture
        let far = all.iter().map(|m| crate::raster::camera::len(*m)).fold(0.01, f64::max);
        let times = self.ask.times.unwrap_or_else(|| ((FAR * 1000.0 / far / 10.0).round() * 10.0).clamp(1.0, 1000.0));
        let paint = |m: V3| shade(&BLUE, -m[2] / most);
        let go = |p: V3, m: V3| [0, 1, 2].map(|k| p[k] + m[k] * times / 1000.0);
        for s in r.slabs.iter().filter(|s| self.shown(&s.on)).collect::<Vec<_>>() {
            let m: Vec<V3> = (0..s.points.len()).map(|i| moved(&s.shift, &factors, i)).collect();
            let q: Vec<V3> = s.points.iter().zip(&m).map(|(p, m)| go(*p, *m)).collect();
            let c: Vec<Rgb> = m.iter().map(|m| paint(*m)).collect();
            let mut drawn: BTreeSet<(usize, usize)> = BTreeSet::new();
            for (n, f) in s.cells.iter().enumerate() {
                let id = self.item(json!({"guid": s.on, "cell": n}));
                self.layer.face(&f.iter().map(|i| q[*i]).collect::<Vec<_>>(), &f.iter().map(|i| c[*i]).collect::<Vec<_>>(), id, false);
                for (j, a) in f.iter().enumerate() {
                    let b = f[(j + 1) % f.len()];
                    if drawn.insert((*a.min(&b), *a.max(&b))) {
                        self.layer.line(q[*a], q[b], mix(c[*a], WHITE, 0.35), 255);
                    }
                }
            }
        }
        for b in r.bars.iter().filter(|b| self.shown(&b.on)).collect::<Vec<_>>() {
            let d = [0, 1, 2].map(|k| b.points[1][k] - b.points[0][k]);
            let flat = d[0].hypot(d[1]);
            let sides = if flat < 0.1 { [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] } else { [[0.0, 0.0, 1.0], [-d[1] / flat, d[0] / flat, 0.0]] };
            let m: Vec<V3> = (0..b.at.len()).map(|i| moved(&b.shift, &factors, i)).collect();
            let ring = |i: usize| {
                let p = go(b.place(i), m[i]);
                [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(u, v)| [0, 1, 2].map(|k| p[k] + THICK * (u * sides[0][k] + v * sides[1][k])))
            };
            for i in 1..b.at.len() {
                if b.at[i] - b.at[i - 1] < 1e-6 {
                    continue;
                }
                let (a, z, ca, cz) = (ring(i - 1), ring(i), paint(m[i - 1]), paint(m[i]));
                let id = self.item(json!({"guid": b.on, "at": i}));
                for j in 0..4 {
                    let n = (j + 1) % 4;
                    self.layer.face(&[a[j], z[j], z[n], a[n]], &[ca, cz, cz, ca], id, false);
                    self.layer.line(a[j], z[j], mix(cz, DARK, 0.35), 255);
                }
            }
        }
        // under what acts long the numbers are the sags that have been held against their limits, each at its worst;
        // otherwise how far down it is
        if calm {
            for (g, p) in r.parts.iter().filter(|x| self.shown(x.0)).collect::<Vec<_>>() {
                for c in p.checks.iter().filter(|c| c.what == "sag" && c.value >= 0.5) {
                    let Some(at) = c.at else { continue };
                    let near = |ps: &mut dyn Iterator<Item = V3>| ps.enumerate().map(|(i, p)| (i, p, [0, 1, 2].iter().map(|k| (p[*k] - at[*k]).powi(2)).sum::<f64>())).min_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.0, x.1));
                    let found = if let Some(s) = r.slabs.iter().find(|s| s.on == *g) {
                        near(&mut s.points.iter().copied()).map(|(i, p)| go(p, moved(&s.shift, &factors, i)))
                    } else {
                        r.bars.iter().find(|b| b.on == *g).and_then(|b| near(&mut (0..b.at.len()).map(|i| b.place(i))).map(|(i, p)| go(p, moved(&b.shift, &factors, i))))
                    };
                    let Some(q) = found else { continue };
                    let text = self.words.mm(c.value);
                    self.label(up(q, 0.1), text, c.share(), g, json!({"mm": c.value, "what": "sag", "share": r3(c.share())}));
                }
            }
        } else {
            for s in r.slabs.iter().filter(|s| self.shown(&s.on)).collect::<Vec<_>>() {
                let low = (0..s.points.len()).map(|i| (i, moved(&s.shift, &factors, i))).min_by(|a, b| a.1[2].total_cmp(&b.1[2]));
                if let Some((i, m)) = low.filter(|l| l.1[2] <= -0.05) {
                    let text = self.words.mm(-m[2]);
                    self.label(up(go(s.points[i], m), 0.1), text, -m[2], &s.on, json!({"mm": r2(-m[2]), "what": "down"}));
                }
            }
        }
        (most, times)
    }

    // ------------------------------------------------------------ forces along the bars

    /// The ends of a force along its bar: at worst the most and the least, else the one line that there is.
    fn ends(&self, f: &Force) -> Vec<Vec<f64>> {
        match &self.factors {
            None => vec![f.most.iter().map(|x| x.max(0.0)).collect(), f.least.iter().map(|x| x.min(0.0)).collect()],
            Some(k) => vec![(0..f.most.len()).map(|i| at_place(f, k, i)).collect()],
        }
    }

    /// The largest number, which is drawn `ask.high` metres high: one scale for the whole house, whatever part is shown.
    fn bars(&mut self) -> f64 {
        let (r, what, kind) = (self.r, self.ask.what, self.ask.kind);
        let list: Vec<&Bar> = r.bars.iter().filter(|b| kind == "all" || self.column(&b.on) == (kind == "column")).collect();
        let lines: Vec<(&Bar, &Force, Vec<Vec<f64>>)> = list.iter().flat_map(|b| b.forces.iter().filter(|f| f.what == what).map(move |f| (*b, f))).map(|(b, f)| (b, f, self.ends(f))).collect();
        // what is inside a column is not bent like a beam: it is not in the scale, and pale
        let at_worst = self.factors.is_none();
        let peaks = |f: &Force| f.peaks.clone().filter(|_| at_worst).unwrap_or_default();
        let most = lines.iter().flat_map(|(b, f, ends)| b.counting().into_iter().flat_map(|i| ends.iter().map(move |w| w[i].abs())).chain(peaks(f).into_iter().map(|p| p.value.abs()))).fold(0.0, f64::max);
        if most < 1e-6 {
            return 0.0;
        }
        let k = self.ask.high / most;
        for (b, f, ends) in lines.into_iter().filter(|l| self.shown(&l.0.on)).collect::<Vec<_>>() {
            let p: Vec<V3> = (0..b.at.len()).map(|i| b.place(i)).collect();
            let ids: Vec<u32> = (0..p.len()).map(|i| if i > 0 { self.item(json!({"guid": b.on, "at": i})) } else { 0 }).collect();
            let far = |p: V3, x: f64| [0, 1, 2].map(|c| p[c] + f.side[c] * x * k);
            let (counting, mut said) = (b.counting(), Vec::new());
            for w in ends {
                let tip = |i: usize| far(p[i], w[i]);
                let own = |x: f64| if x > 0.0 { WARM } else { COLD };
                for i in 1..p.len() {
                    let (x, y) = (w[i - 1], w[i]);
                    if x == 0.0 && y == 0.0 {
                        continue;
                    }
                    // a step stands where both of its places count
                    let clear = if b.at[i] - b.at[i - 1] > 1e-6 { b.is_free(i) } else { b.counts(i - 1) && b.counts(i) };
                    let ink = |x: f64| if clear { own(x) } else { faded(own(x)) };
                    if x * y < 0.0 {
                        let z = between(p[i - 1], p[i], x / (x - y));
                        self.layer.veil3([p[i - 1], z, tip(i - 1)], ids[i], ink(x), 128);
                        self.layer.veil3([z, p[i], tip(i)], ids[i], ink(y), 128);
                    } else if b.at[i] > b.at[i - 1] {
                        self.layer.veil([p[i - 1], p[i], tip(i), tip(i - 1)], ids[i], ink(x + y), 128);
                    }
                    self.layer.line(tip(i - 1), tip(i), ink(x + y), 255);
                }
                for i in [0, p.len() - 1] {
                    if w[i] != 0.0 {
                        self.layer.line(p[i], tip(i), if b.counts(i) { own(w[i]) } else { faded(own(w[i])) }, 255);
                    }
                }
                let hi = counting.iter().copied().max_by(|a, b| w[*a].total_cmp(&w[*b])).filter(|i| w[*i] > 0.0);
                let lo = counting.iter().copied().min_by(|a, b| w[*a].total_cmp(&w[*b])).filter(|i| w[*i] < 0.0);
                said.extend([hi, lo].into_iter().flatten().map(|i| (tip(i), w[i])));
            }
            // the file knows its largest numbers itself
            if let Some(peaks) = f.peaks.as_ref().filter(|_| at_worst) {
                said = peaks.iter().map(|x| (far(x.at, x.value), x.value)).collect();
            }
            for (at, x) in said.into_iter().filter(|s| s.1.abs() > 0.04 * most) {
                let (text, data) = match what {
                    "moment" | "twist" => (self.words.bend(x.abs()), json!({"moment": r2(x)})),
                    _ => (self.words.mass(x.abs()), json!({"force": r2(x)})),
                };
                self.label(at, text, x.abs(), &b.on, data);
            }
        }
        most
    }

    // ------------------------------------------------------------ the moments of the slabs

    fn map(&self, s: &Slab, m: &Force) -> Vec<f64> {
        (0..s.cells.len())
            .map(|i| match &self.factors {
                None if self.ask.top => (-m.least[i]).max(0.0),
                None => m.most[i].max(0.0),
                Some(k) => at_place(m, k, i),
            })
            .collect()
    }

    fn slabs(&mut self) -> f64 {
        let r = self.r;
        // over a support the numbers say nothing: they are not in the scale. The largest stand at the faces of the supports
        let of_peaks = |m: &Force| -> Vec<Peak> { m.peaks.iter().flatten().filter(|p| self.factors.is_none() && (p.value < 0.0) == self.ask.top).cloned().collect() };
        let rows: Vec<(&Slab, Vec<f64>, Option<Vec<Peak>>)> =
            r.slabs.iter().filter_map(|s| s.moments.iter().find(|m| m.what == self.ask.what).map(|m| (s, self.map(s, m), m.peaks.as_ref().filter(|_| self.factors.is_none()).map(|_| of_peaks(m))))).collect();
        let most = rows.iter().flat_map(|(s, v, peaks)| s.counting().into_iter().map(|i| v[i].abs()).chain(peaks.iter().flatten().map(|p| p.value.abs()))).fold(0.0, f64::max);
        if most < 1e-6 {
            return 0.0;
        }
        for (s, v, peaks) in rows.into_iter().filter(|x| self.shown(&x.0.on)).collect::<Vec<_>>() {
            let paint = |x: f64| match (&self.factors, x > 0.0) {
                (None, _) => shade(if self.ask.top { &BLUE } else { &ORANGE }, x / most),
                (_, above) => shade(&two_sided(above), x.abs() / most),
            };
            // over the slab, and not in it
            let (low, high) = s.points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p[2]), h.max(p[2])));
            let top = self.house.bbox(&s.on).map_or(high, |b| b.hi[2]).max(high);
            // one that slopes keeps its slope
            let lift = 0.02 + if high - low < 0.01 { top - high } else { 0.1 };
            let q: Vec<V3> = s.points.iter().map(|p| up(*p, lift)).collect();
            // the colour of a corner is the middle of the cells around it
            let mut around = vec![(0.0, 0.0); q.len()];
            for (n, (f, x)) in s.cells.iter().zip(&v).enumerate() {
                for i in f.iter().filter(|_| !s.over[n]) {
                    around[*i].0 += x;
                    around[*i].1 += 1.0;
                }
            }
            let c: Vec<Rgb> = around.iter().map(|(x, n)| if *n > 0.0 { paint(x / n) } else { HOLD }).collect();
            for (n, f) in s.cells.iter().enumerate() {
                let id = self.item(json!({"guid": s.on, "cell": n}));
                self.layer.face(&f.iter().map(|i| q[*i]).collect::<Vec<_>>(), &f.iter().map(|i| if s.over[n] { HOLD } else { c[*i] }).collect::<Vec<_>>(), id, true);
            }
            let said: Vec<(V3, f64)> = match peaks {
                Some(p) => p.into_iter().map(|p| (p.at, p.value)).collect(),
                None => s.counting().into_iter().max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs())).map(|i| (s.middle(i), v[i])).into_iter().collect(),
            };
            for (at, x) in said.into_iter().filter(|s| s.1.abs() > 0.03 * most) {
                let text = self.words.strip(x.abs());
                self.label(up(at, lift), text, x.abs(), &s.on, json!({"strip": r2(x)}));
            }
        }
        most
    }
}

/// From nothing to a side that is stretched.
fn two_sided(bottom: bool) -> [Rgb; 5] {
    let c = if bottom { ORANGE } else { BLUE };
    [NONE, c[1], c[2], c[3], c[4]]
}

/// What is inside a support: not a number of the bar.
fn faded(c: Rgb) -> Rgb {
    mix(c, GROUND, 0.72)
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [0, 1, 2].map(|k| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t).round() as u8)
}

pub(crate) fn picture(doc: &IfcDoc, r: &Results, ask: &Ask) -> Result<Picture, ApiErr> {
    let house = House::new(doc)?;
    let part = ask.storey.as_deref().map(|s| house.part_named(s, "results")).transpose()?.map(|p| key_of(&house, p));
    let (factors, combination) = ask.factors(r)?.map_or((None, None), |(f, c)| (Some(f), c));
    let calm = ask.mode == Mode::Shape && combination.is_some() && combination == r.calm() && ask.acting.as_ref().is_none_or(|a| a.cases.is_none());
    // what stands in the file is said in its language; of the mistakes nothing does
    let words = if ask.mode == Mode::Mistakes { Words::of(&tongue_of(r, ask), ask.newtons) } else { Words::of(&r.language, ask.newtons) };
    let mut m = Maker { words, house, r, ask, part, factors, layer: Layer::default(), items: Vec::new() };
    let said = m.words.said();
    let scene = m.house.scene;
    let (mut pale, mut hide, mut frame) = (Vec::new(), Vec::new(), Vec::new());
    for (i, info) in scene.infos.iter().enumerate() {
        if crate::view::is_no_thing(&info.class) {
            continue;
        }
        if m.house.of_frame(i) {
            frame.push(i);
            pale.push(&info.guid);
        } else if ask.walls {
            pale.push(&info.guid);
        } else {
            hide.push(&info.guid);
        }
    }
    for i in &frame {
        for (a, b) in edges_of(&scene.draws[*i]) {
            m.layer.line(a, b, EDGE, if matches!(ask.mode, Mode::Used | Mode::Mistakes) { 90 } else { 60 });
        }
    }
    let mut look = json!({"color_by": "none", "filter": {"pale_guids": pale, "hide_guids": hide}, "legend": false});
    let hex = |c: &[Rgb]| c.iter().map(|c| crate::view::hex(*c)).collect::<Vec<_>>();
    let mut out = json!({
        "mode": crate::results::MODES.iter().find(|x| x.1 == ask.mode).map(|x| x.0),
        "combination": match (&m.factors, combination, ask.mode) {
            (_, _, Mode::Used | Mode::Mistakes) => J::Null,
            (None, ..) => json!("worst"),
            (_, Some(c), _) => json!(r.combinations[c].id),
            _ => J::Null,
        },
        "factors": m.factors.as_ref().filter(|_| !matches!(ask.mode, Mode::Used | Mode::Mistakes)),
        "notes": r.notes,
    });
    let nothing = |what: &str| -> ApiErr { Refusal::new("not_found", "results_no_force", format!("the results have no {what}, or it is nowhere above zero")).param("results").details(json!({ "one_of": present(r) })).into() };
    match ask.mode {
        Mode::Used => {
            let values = m.used();
            if values.is_empty() {
                return Err(Refusal::new("not_found", "results_no_checks", "nothing here has been compared with a limit yet").param("results").into());
            }
            let unchecked = r.parts.iter().filter(|(g, p)| m.shown(g) && p.checks.is_empty()).count();
            out["summary"] = said_json(r);
            out["checked"] = json!(values.len());
            out["unchecked"] = json!(unchecked);
            look = json!({
                "color_by": "values", "values": values, "no_value": "pale", "filter": {"hide_guids": hide}, "legend": false,
                "scale": {"unit": "", "limit": 1.0},
            });
            m.layer.heading = said.used.into();
            m.layer.legend = scale_rows(&crate::view::paint(doc, &look)?["legend"], &m.words, true);
            if unchecked > 0 {
                m.layer.legend.push((None, format!("{}: {unchecked}", said.unchecked)));
            }
        }
        Mode::Mistakes => {
            let values = m.left(ask.what);
            if values.is_empty() {
                return Err(Refusal::new("not_found", "results_no_mistakes", "the results do not say what a mistake of the builders leaves of these parts").param("results").details(json!({"one_of": mistakes_in(r)})).into());
            }
            out["what"] = json!(ask.what);
            out["told"] = json!(values.len());
            look = json!({
                "color_by": "values", "values": values, "no_value": "pale", "filter": {"hide_guids": hide}, "legend": false,
                "scale": {"unit": "", "limit": 1.0, "breaks": LEFT.iter().rev().map(|x| 1.0 / x).collect::<Vec<_>>()},
            });
            let lang = tongue_of(r, ask);
            m.layer.heading = if ask.what == "all" { said.left.into() } else { said.left_by.replace("{}", &crate::site::mistake_word(ask.what, &lang)) };
            m.layer.legend = left_rows(&crate::view::paint(doc, &look)?["legend"], &m.words);
            let unsaid = r.parts.keys().filter(|g| m.shown(g) && r.left(g, ask.what).is_none()).count();
            if unsaid > 0 {
                m.layer.legend.push((None, format!("{}: {unsaid}", said.unsaid)));
            }
        }
        Mode::Shape => {
            let (most, times) = m.shape(calm);
            out["times"] = json!(times);
            out["most"] = json!(r2(most));
            out["unit"] = json!("mm");
            out["labels_are"] = json!(if calm { "sag" } else { "down" });
            out["scale"] = json!({"colors": hex(&BLUE), "from": 0.0, "to": r2(most)});
            m.layer.heading = said.down.replace("{}", &m.words.number(times, 0));
            m.layer.legend = ramp(&BLUE, 0.0, most).into_iter().map(|(c, x)| (Some(c), m.words.mm(x))).collect();
            m.layer.legend.push((None, if calm { said.sags } else { said.lows }.into()));
        }
        Mode::Bars => {
            let most = m.bars();
            if most == 0.0 {
                return Err(nothing(ask.what));
            }
            let bends = matches!(ask.what, "moment" | "twist");
            out["what"] = json!(ask.what);
            out["name"] = json!(r.name(ask.what));
            out["most"] = json!(r2(most));
            out["unit"] = json!(if bends { "kN·m" } else { "kN" });
            out["scale"] = json!({"colors": hex(&[COLD, WARM])});
            let text = if bends { m.words.bend(most) } else { m.words.mass(most) };
            m.layer.heading = format!("{}, ≤ {text}", r.name(ask.what));
            // a column has no bottom and no top along its sides
            let (above, below) = match (ask.what, ask.kind) {
                ("axial", _) => (said.pull, said.press),
                ("moment", "beam" | "all") => (said.bottom, said.top),
                _ => ("+", "−"),
            };
            m.layer.legend = vec![(Some(WARM), above.into()), (Some(COLD), below.into())];
            if ask.what == "moment" {
                m.layer.legend.push((None, said.aside.into()));
            }
            if r.bars.iter().any(|b| b.free.is_some()) {
                out["aside"] = json!(crate::view::hex(faded(WARM)));
                m.layer.legend.push((Some(faded(WARM)), said.inside.into()));
            }
        }
        Mode::Slabs => {
            let most = m.slabs();
            if most == 0.0 {
                return Err(nothing(ask.what));
            }
            out["what"] = json!(ask.what);
            out["name"] = json!(r.name(ask.what));
            out["most"] = json!(r2(most));
            out["unit"] = json!("kN·m/m");
            m.layer.heading = r.name(ask.what).to_string();
            if m.factors.is_none() {
                let (scale, side) = if ask.top { (BLUE, said.top) } else { (ORANGE, said.bottom) };
                out["scale"] = json!({"colors": hex(&scale), "from": 0.0, "to": r2(most)});
                m.layer.heading += &format!(", {side}");
                m.layer.legend = ramp(&scale, 0.0, most).into_iter().map(|(c, x)| (Some(c), m.words.strip(x))).collect();
            } else {
                let both: Vec<Rgb> = BLUE[1..].iter().rev().copied().chain([NONE]).chain(ORANGE[1..].iter().copied()).collect();
                out["scale"] = json!({"colors": hex(&both), "from": -r2(most), "to": r2(most)});
                let rows = [(BLUE[4], format!("{}, {}", said.top, m.words.strip(most))), (BLUE[2], m.words.strip(most / 2.0)), (NONE, "0".into()), (ORANGE[2], m.words.strip(most / 2.0)), (ORANGE[4], format!("{}, {}", said.bottom, m.words.strip(most)))];
                m.layer.legend = rows.into_iter().map(|(c, t)| (Some(c), t)).collect();
            }
            if r.slabs.iter().any(|s| s.over.contains(&true)) {
                out["aside"] = json!(crate::view::hex(HOLD));
                m.layer.legend.push((Some(HOLD), said.over.into()));
            }
        }
    }
    if !matches!(ask.mode, Mode::Used | Mode::Mistakes) {
        let by = match (&m.factors, combination) {
            (None, _) => said.worst.to_string(),
            (_, Some(c)) => r.combinations[c].name.clone().unwrap_or_else(|| r.combinations[c].id.clone()),
            (Some(f), None) => r.cases.iter().zip(f).filter(|x| *x.1 != 0.0).map(|x| x.0.name.as_str()).collect::<Vec<_>>().join(" + "),
        };
        m.layer.legend.push((None, by));
    }
    m.layer.notes = r.notes.clone();
    Ok(Picture { look, layer: m.layer, items: m.items, said: out })
}

/// The borders of the colours of what is left of a part, in loads that it carries: under one it falls.
const LEFT: [f64; 4] = [1.0, 1.2, 1.5, 2.0];

/// The rows of a legend of shares, each in the loads that are carried.
fn left_rows(legend: &J, words: &Words) -> Vec<(Option<Rgb>, String)> {
    let rows = legend.as_array().into_iter().flatten().filter(|r| r["none"] != true && r["count"] != 0);
    let say = |x: &J| x.as_f64().map(|x| words.number(1.0 / x, 1));
    rows.map(|r| {
        let text = match (say(&r["to"]), say(&r["from"])) {
            (Some(lo), Some(hi)) => format!("{lo} – {hi}"),
            (Some(lo), None) => format!("≥ {lo}"),
            (None, Some(hi)) => format!("< {hi}"),
            _ => String::new(),
        };
        (r["color"].as_str().and_then(crate::view::parse_colour), format!("{text}: {}", r["count"]))
    })
    .collect()
}

/// The language that the mistakes are told in: that of the request, or that of the file.
fn tongue_of(r: &Results, ask: &Ask) -> String {
    ask.lang.clone().unwrap_or_else(|| r.language.clone())
}

/// The mistakes that the file says something of.
fn mistakes_in(r: &Results) -> Vec<&'static str> {
    MISTAKES.into_iter().filter(|k| r.mistakes.values().flatten().any(|m| *k == "all" || m.what == *k)).collect()
}

/// A mistake in a part in words. Of what is a plate or a block every second bar is meant, of a beam one bar.
fn price(house: &House, r: &Results, m: &Mistake, lang: &str) -> J {
    let line = ["IfcBeam", "IfcMember", "IfcColumn", "IfcPile"].iter().any(|c| house.part_is(&m.guid, c)) || r.bars.iter().any(|b| b.on == m.guid);
    crate::site::Danger { mistake: m.what.clone(), carries: m.carries, watch: false, net: !line }.price_json(lang)
}

/// The colours of a scale and the numbers that they stand for.
fn ramp(scale: &[Rgb], from: f64, to: f64) -> Vec<(Rgb, f64)> {
    let n = (scale.len() - 1).max(1) as f64;
    scale.iter().enumerate().map(|(i, c)| (*c, from + (to - from) * i as f64 / n)).collect()
}

/// The forces of the bars and the moments of the slabs that the file has.
fn present(r: &Results) -> Vec<&'static str> {
    let has = |w: &str| r.bars.iter().flat_map(|b| &b.forces).chain(r.slabs.iter().flat_map(|s| &s.moments)).any(|f| f.what == w);
    FORCES.into_iter().chain(MOMENTS).filter(|w| has(w)).collect()
}

// ------------------------------------------------------------------ in numbers

/// The file against the model: what has been checked, the nearest to its limit first, what there is to be shown, and what
/// these numbers do not say. `all`: with the ends of the forces of every part, as a table needs them.
pub(crate) fn summary(doc: &IfcDoc, r: &Results, name: &str, same: &str, ask: &Ask, all: bool) -> Result<J, ApiErr> {
    let house = House::new(doc)?;
    let lang = tongue_of(r, ask);
    let mut checks: Vec<(&String, &Check)> = r.parts.iter().flat_map(|(g, p)| p.checks.iter().map(move |c| (g, c))).collect();
    checks.sort_by(|a, b| b.1.share().total_cmp(&a.1.share()).then_with(|| a.0.cmp(b.0)));
    let of = |on: &str| r.parts.get(on).and_then(|p| p.storey.clone());
    let count = |key: &str| (r.bars.iter().filter(|b| of(&b.on).as_deref() == Some(key)).count(), r.slabs.iter().filter(|s| of(&s.on).as_deref() == Some(key)).count());
    let stands: Vec<J> = std::iter::once(("base", None))
        .chain(house.storeys.iter().map(|s| (s.guid.as_str(), Some(s.name.as_str()))))
        .chain([("roof", None)])
        .filter_map(|(key, name)| {
            let (bars, slabs) = count(key);
            (bars + slabs > 0).then(|| json!({"key": key, "name": name, "bars": bars, "slabs": slabs}))
        })
        .collect();
    let mut missing: Vec<&str> = r.parts.keys().map(String::as_str).chain(r.bars.iter().map(|b| b.on.as_str())).chain(r.slabs.iter().map(|s| s.on.as_str())).chain(r.piles.iter().map(|p| p.on.as_str())).filter(|g| house.class_of(g).is_none()).collect();
    missing.sort_unstable();
    missing.dedup();
    let mut most: BTreeMap<&str, f64> = BTreeMap::new();
    for (_, c) in &checks {
        let m = most.entry(&c.what).or_default();
        *m = m.max(r3(c.share()));
    }
    let columns = r.bars.iter().filter(|b| house.part_is(&b.on, "IfcColumn")).count();
    let mut out = json!({
        "file": name, "model": same, "title": r.title, "language": r.language, "run": r.run, "summary": said_json(r), "notes": r.notes, "names": r.names,
        "cases": r.cases.iter().map(|c| json!({"id": c.id, "name": c.name, "permanent": c.permanent, "total_kn": c.total_kn, "instead_of": c.instead_of})).collect::<Vec<_>>(),
        "combinations": r.combinations.iter().map(|c| json!({"id": c.id, "name": c.name, "state": c.state, "duration": c.duration, "factors": c.factors, "total_kn": c.total_kn})).collect::<Vec<_>>(),
        "shape_by": r.calm().map(|i| &r.combinations[i].id),
        "checks": checks.iter().map(|(g, c)| {
            let mut o = told(&house, r, g);
            o["storey"] = json!(of(g));
            for (k, v) in check_json(r, c).as_object().into_iter().flatten() {
                // the name of the part stays; the check has its own
                o[if k == "name" { "check" } else { k.as_str() }] = v.clone();
            }
            o
        }).collect::<Vec<_>>(),
        "most": most, "elements": r.parts.len(), "unchecked": r.parts.values().filter(|p| p.checks.is_empty()).count(),
        "parts": stands, "what": present(r), "columns": columns, "beams": r.bars.len() - columns, "slabs": r.slabs.len(), "piles": r.piles.len(),
        "missing": missing,
    });
    if let Some(c) = &r.bars_of {
        let mut worst: Vec<&Mistake> = r.mistakes.values().filter_map(|l| l.first()).collect();
        worst.sort_by(|a, b| a.carries.total_cmp(&b.carries).then_with(|| a.guid.cmp(&b.guid)));
        out["design"] = json!({
            "run": c.run, "kg": c.kg, "stock": c.stock,
            "steel": c.steel.iter().map(|(sold, class)| json!({"grade": sold, "class": class})).collect::<Vec<_>>(),
            "kinds": mistakes_in(r).into_iter().filter(|k| *k != "all").map(|k| json!({"what": k, "name": crate::site::mistake_word(k, &lang)})).collect::<Vec<_>>(),
            "mistakes": worst.iter().map(|m| {
                let mut o = told(&house, r, &m.guid);
                o["storey"] = json!(of(&m.guid));
                o["watch"] = json!(r.watch.iter().any(|w| w.guid == m.guid));
                for (k, v) in price(&house, r, m, &lang).as_object().into_iter().flatten() { o[k.as_str()] = v.clone(); }
                o
            }).collect::<Vec<_>>(),
        });
    }
    if all {
        let row = |guid: &str, more: Vec<(&str, J)>| {
            let mut o = told(&house, r, guid);
            o["storey"] = json!(of(guid));
            for (k, v) in more {
                o[k] = v;
            }
            // the columns, the beams, what is under them; each by its axes, but a pile by its number
            let class = |c: &str| house.part_is(guid, c);
            let rank = if class("IfcColumn") { 0 } else if class("IfcFooting") { 2 } else { 1 };
            let axes = if class("IfcPile") { "" } else { o["axes"].as_str().unwrap_or("") }.to_string();
            (rank, axes, o["name"].as_str().unwrap_or("").to_string(), o)
        };
        let table = |mut rows: Vec<(u8, String, String, J)>| -> J {
            rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| natural(&a.1, &b.1)).then_with(|| natural(&a.2, &b.2)));
            rows.into_iter().map(|x| x.3).collect()
        };
        // what lies on the house at one time, and what a pile has of it
        let on = together(&r.cases);
        let forces = |f: &[Force], on: &[usize]| -> J { f.iter().map(|f| whole(r, f, on, None)).collect() };
        out["table"] = json!({
            "bars": table(r.bars.iter().map(|b| row(&b.on, vec![("forces", forces(&b.forces, &b.counting())), ("length_mm", json!((b.at[b.at.len() - 1] * 1000.0).round()))])).collect()),
            "slabs": table(r.slabs.iter().map(|s| row(&s.on, vec![("moments", forces(&s.moments, &s.counting()))])).collect()),
            "piles": table(r.piles.iter().map(|p| row(&p.on, vec![("kn", p.kn.iter().map(|k| k[2]).collect()), ("all_kn", json!(r2(p.kn.iter().zip(&on).map(|(k, f)| k[2] * f).sum()))), ("down_mm", json!(r2(sum(&p.down_mm, &on))))])).collect()),
        });
    }
    Ok(out)
}

/// What the calculation shows, in the sentences of the file.
fn said_json(r: &Results) -> J {
    r.summary.iter().map(|s| json!({"text": s.text, "on": s.on, "bad": s.bad})).collect()
}

/// The ends of a force over the whole of its part, there where they count: the places `on`, and the largest numbers that
/// the file has, each with the combination that it stands under.
fn whole(r: &Results, f: &Force, on: &[usize], factors: Option<&[f64]>) -> J {
    let mut o = ends(r, f, on, factors);
    if let Some(peaks) = &f.peaks {
        for p in peaks {
            let k = if p.value < 0.0 { "least" } else { "most" };
            let x = o[k].as_f64().unwrap_or(0.0);
            o[k] = json!(r2(if p.value < 0.0 { x.min(p.value) } else { x.max(p.value) }));
        }
        o["peaks"] = peaks.iter().map(|p| json!({"value": r2(p.value), "at": p.at, "combination": r.combinations[p.combination].id})).collect();
    }
    o
}

/// The ends of a force over the places `on`, and what it is there under `factors`.
fn ends(r: &Results, f: &Force, on: &[usize], factors: Option<&[f64]>) -> J {
    let least = on.iter().map(|i| f.least[*i]).fold(f64::INFINITY, f64::min);
    let most = on.iter().map(|i| f.most[*i]).fold(f64::NEG_INFINITY, f64::max);
    let mut o = json!({"what": f.what, "name": r.name(&f.what), "axis": axis(f), "least": r2(least), "most": r2(most)});
    if let Some(k) = factors {
        let now: Vec<f64> = on.iter().map(|i| at_place(f, k, *i)).collect();
        o["now"] = json!([r2(now.iter().copied().fold(f64::INFINITY, f64::min)), r2(now.iter().copied().fold(f64::NEG_INFINITY, f64::max))]);
    }
    o
}

/// Of a force that acts in one of two planes: along which axis it is drawn. None for a beam that bends down.
fn axis(f: &Force) -> Option<&'static str> {
    match f.side {
        _ if f.what == "axial" || f.what == "twist" => None,
        [x, ..] if x.abs() > 0.7 => Some("x"),
        [_, y, _] if y.abs() > 0.7 => Some("y"),
        _ => None,
    }
}

/// `of`: all that is known of one part of the frame, by GlobalId. `at` (a place of a bar) and `cell` (of a slab) say it of
/// that place alone, as the things of a picture name it.
pub(crate) fn of_part(doc: &IfcDoc, r: &Results, ask: &Ask, guid: &str, at: Option<usize>, cell: Option<usize>) -> Result<J, ApiErr> {
    let house = House::new(doc)?;
    let Some(p) = r.parts.get(guid) else {
        return Err(Refusal::new("not_found", "results_no_element", format!("the results say nothing of {guid}")).param("of").into());
    };
    let factors = ask.factors(r)?.map(|f| f.0);
    let mut out = told(&house, r, guid);
    out["storey"] = json!(p.storey);
    out["checks"] = p.checks.iter().map(|c| check_json(r, c)).collect();
    if let Some(l) = r.mistakes.get(guid) {
        out["mistakes"] = l.iter().map(|m| price(&house, r, m, &tongue_of(r, ask))).collect();
    }
    let ends = |f: &Force, on: &[usize]| ends(r, f, on, factors.as_deref());
    let whole = |f: &Force, on: &[usize]| whole(r, f, on, factors.as_deref());
    let no_place = |k: &str, n: usize| -> ApiErr { Refusal::bad("param_out_of_range", format!("\"{k}\" is a place from 0 to {}", n.saturating_sub(1))).param(k).into() };
    if let Some(b) = r.bars.iter().find(|b| b.on == guid) {
        let all = b.counting();
        out["length_mm"] = json!((b.at[b.at.len() - 1] * 1000.0).round());
        out["forces"] = b.forces.iter().map(|f| whole(f, &all)).collect();
        if let Some(i) = at {
            if i >= b.at.len() {
                return Err(no_place("at", b.at.len()));
            }
            let mut here = json!({"mm": (b.at[i] * 1000.0).round(), "counts": b.counts(i), "forces": b.forces.iter().map(|f| ends(f, &[i])).collect::<Vec<_>>()});
            if let Some(k) = &factors {
                here["moved_mm"] = json!(moved(&b.shift, k, i).map(r2));
            }
            out["here"] = here;
        }
    }
    if let Some(s) = r.slabs.iter().find(|s| s.on == guid) {
        let all = s.counting();
        out["moments"] = s.moments.iter().map(|f| whole(f, &all)).collect();
        if let Some(n) = cell {
            let Some(c) = s.cells.get(n) else { return Err(no_place("cell", s.cells.len())) };
            let mut here = json!({"at": s.middle(n), "counts": !s.over[n], "moments": s.moments.iter().map(|f| ends(f, &[n])).collect::<Vec<_>>()});
            if let Some(k) = &factors {
                let all: Vec<V3> = c.iter().map(|i| moved(&s.shift, k, *i)).collect();
                here["moved_mm"] = json!([0, 1, 2].map(|k| r2(all.iter().map(|m| m[k]).sum::<f64>() / all.len() as f64)));
            }
            out["here"] = here;
        }
    }
    if let Some(p) = r.piles.iter().find(|p| p.on == guid) {
        let k = factors.unwrap_or_else(|| together(&r.cases));
        out["by_case"] = p.kn.iter().zip(&k).map(|(f, k)| r2(f[2] * k)).collect();
        out["kn"] = json!(r2(p.kn.iter().zip(&k).map(|(f, k)| f[2] * k).sum()));
        out["down_mm"] = json!(r2(p.down_mm.iter().zip(&k).map(|(d, k)| d * k).sum()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_written_as_builders_and_engineers_do() {
        let w = |ru, newtons| Words { lang: if ru { "ru" } else { "vi" }.into(), comma: true, ru, newtons };
        assert_eq!((w(true, false).bend(5.0), w(true, false).bend(89.39), w(true, true).bend(9.13)), ("0,51 т·м".into(), "9,1 т·м".into(), "9,1 кН·м".into()));
        assert_eq!((w(true, false).strip(15.31), w(false, true).strip(3.06)), ("1561 кг·м/м".into(), "3,1 kN·m/m".into()));
        assert_eq!(w(false, false).said().top, "top stretched");
    }

    #[test]
    fn a_scale_runs_from_its_first_number_to_its_last() {
        let r = ramp(&BLUE, 0.0, 8.0);
        assert_eq!((r[0], r[2].1, r[4]), ((BLUE[0], 0.0), 4.0, (BLUE[4], 8.0)));
        assert_eq!((shade(&BLUE, 0.5), shade(&BLUE, 7.0)), (BLUE[2], BLUE[4]));
    }
}
