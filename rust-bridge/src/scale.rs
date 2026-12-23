// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A scale of colours for numbers: elements that differ in a number (how much of its strength a beam uses, the thickness of
//! a wall, an area) are painted in a few steps that a person can tell apart and find in a legend.
//!
//! - A step holds its upper border: with a limit of 1 a beam that uses exactly 1.0 is still within it.
//! - The borders are round numbers. When a few large numbers would push all the others into one step, the borders follow the
//!   numbers instead, so that the steps have about as many elements each.
//! - Up to seven different numbers get a colour each and no borders at all.
//! - With a limit the steps are parts of it, what comes near it is amber and what is above is red. All colours are told
//!   apart by people who do not see red or green, and in every ramp a larger number is darker.
use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;

type Rgb = [u8; 3];

/// Numbers from small to large.
const RAMP: [Rgb; 7] =
    [[0xF6, 0xEC, 0x9A], [0xC3, 0xDF, 0x7F], [0x7F, 0xC9, 0x8A], [0x3F, 0xA8, 0x9D], [0x2F, 0x80, 0xA8], [0x34, 0x56, 0x9C], [0x35, 0x2A, 0x70]];
/// Within a limit, near it, above it.
const WITHIN: [Rgb; 3] = [[0xB5, 0xD5, 0xF1], [0x6F, 0xA8, 0xDA], [0x2B, 0x6C, 0xB0]];
const NEAR: Rgb = [0xF5, 0xB0, 0x31];
const ABOVE: [Rgb; 2] = [[0xC8, 0x20, 0x1E], [0x6E, 0x0E, 0x12]];

/// The parts of a limit that are the borders of its steps, when no others are asked for.
const PARTS: [f64; 4] = [0.5, 0.7, 0.9, 1.0];
/// From this part of the limit on a step is "near" it.
const NEAR_FROM: f64 = 0.85;
const MOST_EXACT: usize = 7;
const MOST_BREAKS: usize = 10;
/// A step with more than this share of all numbers says nothing about them.
const CROWDED: f64 = 0.7;

/// What a request asks of the scale (`scale`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    /// What the numbers are, for the head of the legend.
    pub title: Option<String>,
    pub unit: Option<String>,
    pub breaks: Option<Vec<f64>>,
    pub limit: Option<f64>,
    /// `"limit": false`: none, not even the one that the numbers would have by themselves.
    pub no_limit: bool,
}

/// `scale` of a request: not said, switched off (`false`), or wanted (`true`, `"auto"`, an object).
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Nothing,
    Off,
    On(Spec),
}

fn bad(msg: impl Into<String>) -> ApiErr {
    ("bad_args".to_string(), msg.into())
}

impl Asked {
    pub fn parse(v: Option<&Value>) -> Result<Asked, ApiErr> {
        let o = match v {
            None | Some(Value::Null) => return Ok(Asked::Nothing),
            Some(Value::Bool(false)) => return Ok(Asked::Off),
            Some(Value::Bool(true)) => return Ok(Asked::On(Spec::default())),
            Some(Value::String(s)) if s == "auto" => return Ok(Asked::On(Spec::default())),
            Some(Value::Object(o)) => o,
            Some(_) => return Err(bad("scale is true, false or an object {title, unit, breaks, limit}")),
        };
        if let Some(k) = o.keys().find(|k| !["title", "unit", "breaks", "limit"].contains(&k.as_str())) {
            return Err(bad(format!("scale has no {k:?}; it takes title, unit, breaks and limit")));
        }
        let text = |k: &str| match o.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
            Some(_) => Err(bad(format!("scale.{k} must be a string"))),
        };
        let number = |v: &Value, what: &str| v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(format!("{what} must be a number")));
        let breaks = match o.get("breaks") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => {
                let list = a.iter().map(|x| number(x, "scale.breaks: every border")).collect::<Result<Vec<f64>, _>>()?;
                if list.is_empty() || list.len() > MOST_BREAKS || list.windows(2).any(|w| w[0] >= w[1]) {
                    return Err(bad(format!("scale.breaks must be 1 to {MOST_BREAKS} numbers, each larger than the one before")));
                }
                Some(list)
            }
            Some(_) => return Err(bad("scale.breaks must be an array of numbers")),
        };
        let limit = match o.get("limit") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => None,
            Some(x) => Some(number(x, "scale.limit")?).filter(|x| *x > 0.0).map(Some).ok_or_else(|| bad("scale.limit must be above 0"))?,
        };
        Ok(Asked::On(Spec { title: text("title")?, unit: text("unit")?, breaks, limit, no_limit: o.get("limit") == Some(&Value::Bool(false)) }))
    }
}

/// One step: the numbers above `from` up to and with `to` (`None`: no border on that side); both are the number itself
/// when every number has a colour of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub rgb: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub steps: Vec<Step>,
    pub limit: Option<f64>,
    /// Every step is one number.
    pub exact: bool,
}

/// `x` without the noise of its last binary digits.
fn clean(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return 0.0;
    }
    let digits = 9 - x.abs().log10().floor() as i32;
    let k = 10f64.powi(digits.clamp(-300, 300));
    let y = (x * k).round() / k;
    if y.is_finite() { y } else { x }
}

/// The smallest of 1, 2, 2.5, 5 and 10 times a power of ten that is not less than `x`.
fn round_step(x: f64) -> f64 {
    let p = 10f64.powf(x.log10().floor());
    let n = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().find(|n| n * p >= x * (1.0 - 1e-9)).unwrap_or(10.0);
    clean(n * p)
}

/// Borders at round numbers, equally far from each other.
fn even(lo: f64, hi: f64) -> Vec<f64> {
    let span = hi - lo;
    let step = round_step(span / 6.0);
    if !(step.is_finite() && step > 0.0) {
        return Vec::new();
    }
    let first = (lo / step).floor() as i64;
    (0..12).map(|k| clean((first + k) as f64 * step)).filter(|b| *b > lo + span * 1e-9 && *b < hi - span * 1e-9).collect()
}

/// Borders with about as many of the (sorted) numbers between them, rounded as far as the numbers allow.
fn by_count(sorted: &[f64]) -> Vec<f64> {
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    let mut out: Vec<f64> = Vec::new();
    for k in 1..6 {
        let i = sorted.len() * k / 6;
        // the border may stand anywhere up to the next number: the roundest place there is the best one
        let (at, next) = (sorted[i.saturating_sub(1)], sorted[i..].iter().copied().find(|x| *x > sorted[i.saturating_sub(1)]));
        let Some(next) = next else { continue };
        let mut unit = round_step(next.abs().max(at.abs()).max(f64::MIN_POSITIVE));
        let mut b = at;
        for _ in 0..12 {
            let x = clean((at / unit - 1e-9).ceil() * unit);
            if x >= at && x < next {
                b = x;
                break;
            }
            unit /= 10.0;
        }
        if b >= lo && b < hi && out.last().is_none_or(|l| b > *l) {
            out.push(b);
        }
    }
    out
}

/// The share of the fullest step.
fn fullest(sorted: &[f64], borders: &[f64]) -> f64 {
    let mut n = vec![0usize; borders.len() + 1];
    for x in sorted {
        n[place(borders, *x)] += 1;
    }
    n.into_iter().max().unwrap_or(0) as f64 / sorted.len().max(1) as f64
}

/// The step of a number; a border belongs to the step below it.
fn place(borders: &[f64], x: f64) -> usize {
    borders.iter().take_while(|b| x > **b + b.abs() * 1e-9).count()
}

fn pick(ramp: &[Rgb], k: usize, n: usize) -> Rgb {
    if n <= 1 {
        return ramp[ramp.len() / 2];
    }
    let at = k as f64 / (n - 1) as f64 * (ramp.len() - 1) as f64;
    let i = (at.floor() as usize).min(ramp.len() - 2);
    let t = at - i as f64;
    [0, 1, 2].map(|c| (ramp[i][c] as f64 + (ramp[i + 1][c] as f64 - ramp[i][c] as f64) * t).round() as u8)
}

impl Scale {
    /// The scale of `numbers` (finite ones); `None` when there are none.
    pub fn of(numbers: &[f64], spec: &Spec) -> Option<Scale> {
        let mut sorted: Vec<f64> = numbers.iter().copied().filter(|x| x.is_finite()).collect();
        sorted.sort_by(f64::total_cmp);
        let (lo, hi) = (*sorted.first()?, *sorted.last()?);
        if spec.breaks.is_none() && spec.limit.is_none() {
            let mut own: Vec<f64> = sorted.iter().map(|x| clean(*x)).collect();
            own.dedup();
            if own.len() <= MOST_EXACT {
                let n = own.len();
                let steps = own.iter().enumerate().map(|(k, x)| Step { from: Some(*x), to: Some(*x), rgb: pick(&RAMP, k, n) }).collect();
                return Some(Scale { steps, limit: None, exact: true });
            }
        }
        let borders = match (&spec.breaks, spec.limit) {
            (Some(b), None) => b.clone(),
            (Some(b), Some(limit)) => {
                let mut b = b.clone();
                if !b.iter().any(|x| (x - limit).abs() <= limit * 1e-9) {
                    b.push(limit);
                    b.sort_by(f64::total_cmp);
                }
                b
            }
            (None, Some(limit)) => PARTS.iter().map(|p| clean(p * limit)).collect(),
            (None, None) => {
                let even = even(lo, hi);
                let own = if fullest(&sorted, &even) > CROWDED { by_count(&sorted) } else { Vec::new() };
                if own.len() >= 2 && fullest(&sorted, &own) < fullest(&sorted, &even) { own } else { even }
            }
        };
        let n = borders.len() + 1;
        let below = |k: usize| spec.limit.is_some_and(|l| borders.get(k).is_some_and(|to| *to <= l * (1.0 + 1e-9)));
        let near = |k: usize| spec.limit.is_some_and(|l| below(k) && k > 0 && borders[k - 1] >= l * NEAR_FROM);
        let within = (0..n).filter(|k| below(*k) && !near(*k)).count();
        let above = (0..n).filter(|k| !below(*k)).count();
        let steps = (0..n)
            .map(|k| {
                let rgb = if spec.limit.is_none() {
                    pick(&RAMP, k, n)
                } else if near(k) {
                    NEAR
                } else if below(k) {
                    pick(&WITHIN, k, within)
                } else if above == 1 {
                    ABOVE[0]
                } else {
                    pick(&ABOVE, k - (n - above), above)
                };
                Step { from: (k > 0).then(|| borders[k - 1]), to: borders.get(k).copied(), rgb }
            })
            .collect();
        Some(Scale { steps, limit: spec.limit, exact: false })
    }

    pub fn step_of(&self, x: f64) -> usize {
        if self.exact {
            let far = |s: &Step| (s.from.unwrap_or(0.0) - x).abs();
            return (0..self.steps.len()).min_by(|a, b| far(&self.steps[*a]).total_cmp(&far(&self.steps[*b]))).unwrap_or(0);
        }
        let borders: Vec<f64> = self.steps.iter().filter_map(|s| s.to).collect();
        place(&borders, x)
    }
}

/// A number as a legend shows it: no more digits than it needs.
pub fn text(x: f64) -> String {
    let x = clean(x);
    if x != 0.0 && (x.abs() >= 1e9 || x.abs() < 1e-4) {
        return format!("{x:e}");
    }
    x.to_string()
}

impl Step {
    pub fn label(&self) -> String {
        match (self.from, self.to) {
            (Some(a), Some(b)) if a == b => text(a),
            (Some(a), Some(b)) => format!("{} - {}", text(a), text(b)),
            (None, Some(b)) => format!("<= {}", text(b)),
            (Some(a), None) => format!("> {}", text(a)),
            (None, None) => "all".to_string(),
        }
    }

    pub fn json(&self, count: usize) -> Value {
        json!({"color": crate::view::hex(self.rgb), "label": self.label(), "count": count, "from": self.from, "to": self.to})
    }
}

/// Names under which programs write how much of its strength an element uses, without the signs between the words.
const USE_OF_STRENGTH: &[&str] = &[
    "utilization", "utilisation", "utilizationratio", "utilisationratio", "utilizationfactor", "utilisationfactor", "maxutilization",
    "maxutilisation", "unityratio", "unitycheck", "demandcapacityratio", "dcr", "ausnutzung", "коэффициентиспользования", "использование",
];

/// Whether a property of this name says how much of its strength an element uses: its limit is 1.
pub fn is_use_of_strength(name: &str) -> bool {
    let plain: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    USE_OF_STRENGTH.contains(&plain.as_str())
}

/// The limit of such numbers: 1, or 100 when they are written in percent.
pub fn limit_of_use(numbers: &[f64]) -> f64 {
    let mut sorted = numbers.to_vec();
    sorted.sort_by(f64::total_cmp);
    if sorted.get(sorted.len() / 2).is_some_and(|m| *m > 3.0) { 100.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn borders(s: &Scale) -> Vec<f64> {
        s.steps.iter().filter_map(|s| s.to).collect()
    }

    fn auto(numbers: &[f64]) -> Scale {
        Scale::of(numbers, &Spec::default()).unwrap()
    }

    #[test]
    fn a_limit_has_its_steps_and_holds_itself() {
        let s = Scale::of(&[0.2, 0.55, 0.8, 0.95, 1.0, 1.3], &Spec { limit: Some(1.0), ..Spec::default() }).unwrap();
        assert_eq!(borders(&s), [0.5, 0.7, 0.9, 1.0]);
        let steps: Vec<usize> = [0.2, 0.5, 0.500001, 0.8, 0.95, 1.0, 1.0001, 7.0].iter().map(|x| s.step_of(*x)).collect();
        assert_eq!(steps, [0, 0, 1, 2, 3, 3, 4, 4]);
        assert_eq!(s.steps[3].rgb, NEAR);
        assert_eq!(s.steps[4].rgb, ABOVE[0]);
        assert_eq!(s.steps.iter().map(Step::label).collect::<Vec<_>>(), ["<= 0.5", "0.5 - 0.7", "0.7 - 0.9", "0.9 - 1", "> 1"]);
        // the same in percent
        assert_eq!(borders(&Scale::of(&[20.0, 130.0], &Spec { limit: Some(100.0), ..Spec::default() }).unwrap()), [50.0, 70.0, 90.0, 100.0]);
    }

    #[test]
    fn borders_of_ones_own_take_the_limit_in() {
        let spec = Spec { breaks: Some(vec![0.25, 0.75, 1.5]), limit: Some(1.0), ..Spec::default() };
        let s = Scale::of(&[0.1, 2.0], &spec).unwrap();
        assert_eq!(borders(&s), [0.25, 0.75, 1.0, 1.5]);
        assert_eq!(s.steps[0].rgb, WITHIN[0]);
        assert_eq!(s.steps[3].rgb, ABOVE[0], "above the limit, and the darker red after it");
        assert_eq!(s.steps[4].rgb, ABOVE[1]);
    }

    #[test]
    fn few_numbers_have_a_colour_each() {
        let s = auto(&[0.38, 0.12, 0.2, 0.12, 0.1 + 0.02]);
        assert!(s.exact);
        assert_eq!(s.steps.iter().map(Step::label).collect::<Vec<_>>(), ["0.12", "0.2", "0.38"]);
        assert_eq!([0.12, 0.2, 0.38].map(|x| s.step_of(x)), [0, 1, 2]);
        assert_eq!(auto(&[5.0, 5.0]).steps.len(), 1);
    }

    #[test]
    fn many_numbers_have_round_borders() {
        let numbers: Vec<f64> = (0..200).map(|i| 1.37 + i as f64 * 0.0931).collect();
        let s = auto(&numbers);
        assert_eq!(borders(&s), [5.0, 10.0, 15.0]);
        assert!(numbers.iter().all(|x| {
            let step = &s.steps[s.step_of(*x)];
            step.from.is_none_or(|a| *x > a) && step.to.is_none_or(|b| *x <= b)
        }));
        let small: Vec<f64> = (0..60).map(|i| i as f64 * 1e-3).collect();
        assert_eq!(borders(&auto(&small)), [0.01, 0.02, 0.03, 0.04, 0.05]);
        let negative: Vec<f64> = (0..60).map(|i| i as f64 - 30.0).collect();
        assert_eq!(borders(&auto(&negative)), [-20.0, -10.0, 0.0, 10.0, 20.0]);
    }

    /// One slab of 900 m2 among walls of 1 to 12: in even steps every wall would be in the first one.
    #[test]
    fn a_few_large_numbers_do_not_hide_the_others() {
        let mut numbers: Vec<f64> = (0..120).map(|i| 1.0 + (i % 12) as f64 + 0.01 * i as f64).collect();
        numbers.push(900.0);
        let s = auto(&numbers);
        assert!(s.steps.len() >= 4, "{:?}", borders(&s));
        let mut sorted = numbers.clone();
        sorted.sort_by(f64::total_cmp);
        assert!(fullest(&sorted, &borders(&s)) < 0.35, "{:?}", borders(&s));
        assert!(borders(&s).iter().all(|b| text(*b).len() <= 4), "round where the numbers leave room: {:?}", borders(&s));
    }

    #[test]
    fn larger_is_darker_in_every_ramp() {
        let light = |c: Rgb| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
        for n in 2..=11 {
            let c: Vec<f64> = (0..n).map(|k| light(pick(&RAMP, k, n))).collect();
            assert!(c.windows(2).all(|w| w[0] > w[1] + 3.0), "{n}: {c:?}");
        }
        assert!(light(WITHIN[0]) > light(WITHIN[1]) && light(WITHIN[1]) > light(WITHIN[2]) && light(ABOVE[0]) > light(ABOVE[1]));
    }

    #[test]
    fn what_a_request_says_of_the_scale_is_checked() {
        let p = |v: Value| Asked::parse(Some(&v));
        assert_eq!(Asked::parse(None).unwrap(), Asked::Nothing);
        assert_eq!(p(json!(false)).unwrap(), Asked::Off);
        assert_eq!(p(json!("auto")).unwrap(), Asked::On(Spec::default()));
        let spec = Spec { title: Some("Use".into()), unit: Some("kN".into()), breaks: Some(vec![1.0, 2.0]), limit: Some(3.0), no_limit: false };
        assert_eq!(p(json!({"title": " Use ", "unit": "kN", "breaks": [1, 2], "limit": 3})).unwrap(), Asked::On(spec));
        assert_eq!(p(json!({"limit": false})).unwrap(), Asked::On(Spec { no_limit: true, ..Spec::default() }));
        for wrong in [
            json!({"limit": true}), json!({"breaks": []}), json!({"breaks": [2, 1]}), json!({"breaks": [1, 1]}), json!({"breaks": ["1"]}), json!({"breaks": 3}),
            json!({"limit": 0}), json!({"limit": "1"}), json!({"limits": 1}), json!({"title": 1}), json!(5), json!("rainbow"),
            json!({"breaks": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]}),
        ] {
            assert_eq!(p(wrong.clone()).unwrap_err().0, "bad_args", "{wrong}");
        }
    }

    #[test]
    fn the_use_of_strength_is_known_by_its_names() {
        for yes in ["Utilization", "Utilisation ratio", "UTILIZATION_RATIO", "Unity Check", "DCR", "Коэффициент использования"] {
            assert!(is_use_of_strength(yes), "{yes}");
        }
        for no in ["Ratio", "FireRating", "UtilizationType", ""] {
            assert!(!is_use_of_strength(no), "{no}");
        }
        assert_eq!(limit_of_use(&[0.3, 0.9, 1.4]), 1.0);
        assert_eq!(limit_of_use(&[30.0, 90.0, 140.0]), 100.0);
    }

    #[test]
    fn numbers_are_written_as_short_as_they_are() {
        assert_eq!([0.1 + 0.2, 12.0, 0.0, -2.5, 1234567.0].map(text), ["0.3", "12", "0", "-2.5", "1234567"]);
        assert_eq!(text(2.5e-7), "2.5e-7");
    }
}
