// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C15.3–15.5: stairs that are measured, fitted and cut through the slab above.
//!
//!  - A stair of SikkatuCAD (the `stair` preset, `stair_fit`) keeps its numbers in `SKT_Stair` under the names of
//!    `Pset_StairCommon` (`NumberOfRiser`, `NumberOfTreads`, `RiserHeight`, `TreadLength`, `WalkingLineOffset`,
//!    `NosingLength`, `WaistThickness`) plus `Layout`, `Turn`, `Width`, `Height`, `Norms`; the standard set gets the
//!    same values. Its frame: the origin at the foot of the first riser in the middle of the width, x up the run.
//!    Layouts: `straight`; `l` (a landing as deep as the flight is wide, then a quarter turn); `u` (a landing across
//!    both flights, a half turn). Equal risers.
//!  - read `stair_measure {target, norms?}`: risers and treads apart, each riser height and their spread, the going on
//!    the walking line, the width, the landings, the headroom over the nosings up to the first slab, beam, stair or
//!    duct and where it is least, whether the arrival in front of the top step is free and whether the slab above
//!    has an opening over the flight. The numbers are checked against the norms (`norms`: `th`, `ru` or the preset the
//!    stair was fitted to; the presets and their sources are in the palette, `stair_norms`); without norms:
//!    `targets_not_set`. The going follows the step rule `2r + g` = 600..640 mm (630 aimed at). A stair of another
//!    program has no `SKT_Stair`: its numbers are read off its body (`ifc_stair_body.rs`), and `from` says so.
//!  - action `stair_fit {layout?, turn?, risers?, going?, width?, height?, norms?, max_length?, max_width?}` on a
//!    stair: equal risers for the storey height and the norms, the layout asked; one that does not fit in
//!    `max_length` x `max_width` is refused (`stair_does_not_fit`) with alternatives, each saying what changes and
//!    which norms it breaks. The reply carries the new `stair_measure`.
//!  - A stair that arrives on the storey above cuts the slab there: a derived `IfcOpeningElement`
//!    (`SKT_Auto.Source = stair`) as wide as the stair and as long as the headroom of its norms needs over the nosings
//!    (without norms: the whole plan), made again when the stair moves or is fitted, gone when the stair goes. A stair
//!    with no storey above (a porch) cuts nothing.

use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{extrude, named, placement, r, rect_profile, run_batch};
use super::ifc_edit::{apply_pt, cascade_remove, find_guid, guid, is_a, num, relations_of, Touched, IV, V3};
use super::ifc_mep::{attr_ref, write_props};
use super::ifc_penetration::{bodies, container_of, host_site, prop_text, ray_triangle, AUTO_SET};
use super::*;
use crate::refusal::Refusal;

pub(super) const STAIR_SET: &str = "SKT_Stair";
const UP: V3 = [0.0, 0.0, 1.0];
const WAIST: f64 = 0.15;
/// How near a limit a number may lie on its wrong side: the numbers read off a body are those of its rounded corners.
const EDGE: f64 = 5e-5;

fn rules() -> &'static J {
    &super::ifc_palette::palette_raw()["stair_norms"]
}

/// The norms of a preset (`th`, `ru`), `None` when the name is not one.
fn norms(name: &str) -> Option<&'static J> {
    rules()["presets"].get(name).filter(|v| v.is_object())
}

fn tget(t: &J, k: &str) -> Option<f64> {
    t.get(k).and_then(|x| x.as_f64())
}

/// A stair laid out in its own frame.
#[derive(Clone, Debug)]
struct Plan {
    layout: String,
    turn: f64,
    risers: usize,
    first: usize,
    riser: f64,
    going: f64,
    width: f64,
    walking: f64,
    /// The body: plates with steps on them and landings, as the parts of a `boxes` shape.
    parts: Vec<J>,
    /// the nosings on the walking line: (point at the top of the tread, local)
    nosings: Vec<V3>,
    /// the top edge of the last flight and the direction one walks off it
    arrival: (V3, V3),
    /// the box of the plan: x0, x1, y0, y1
    plan: [f64; 4],
    landings: Vec<f64>,
}

impl Plan {
    fn treads(&self) -> usize {
        self.risers - 1 - self.landings.len()
    }
    fn length(&self) -> f64 {
        self.plan[1] - self.plan[0]
    }
    fn breadth(&self) -> f64 {
        self.plan[3] - self.plan[2]
    }
}

/// What a stair measures, whatever that was read from.
pub(super) struct Numbers {
    /// `numbers` (`SKT_Stair`) or `body`.
    pub from: &'static str,
    /// `straight`, `l`, `u`; read off a body also `winding`.
    pub layout: String,
    /// The height of every riser, from the floor up.
    pub risers: Vec<f64>,
    pub treads: usize,
    /// The least going, and how much wider the widest one is.
    pub going: f64,
    pub going_spread: f64,
    pub walking: Option<f64>,
    pub width: f64,
    pub landings: Vec<f64>,
    /// The box of the plan, along the first flight and across it.
    pub length: f64,
    pub breadth: f64,
    /// The highest rise without a landing.
    pub flight_rise: f64,
    /// The nosings, in the world.
    pub nosings: Vec<V3>,
    /// The top edge of the last flight and the way one walks off it, in the world.
    pub arrival: (V3, V3),
    /// The heights of the floor it starts from and of the one it arrives on.
    pub floor: f64,
    pub top: f64,
}

impl Numbers {
    /// The numbers of a stair of SikkatuCAD, which stands where `world` says.
    fn of(p: &Plan, world: &ifc::geometry::Transform) -> Numbers {
        let height = p.risers as f64 * p.riser;
        let (at, d) = p.arrival;
        let (a, b) = (apply_pt(world, at), apply_pt(world, [at[0] + d[0], at[1] + d[1], at[2] + d[2]]));
        Numbers {
            from: "numbers",
            layout: p.layout.clone(),
            risers: vec![p.riser; p.risers],
            treads: p.treads(),
            going: p.going,
            going_spread: 0.0,
            walking: Some(p.walking),
            width: p.width,
            landings: p.landings.clone(),
            length: p.length(),
            breadth: p.breadth(),
            flight_rise: if p.layout == "straight" { p.risers } else { p.first.max(p.risers - p.first) } as f64 * p.riser,
            nosings: p.nosings.iter().map(|n| apply_pt(world, *n)).collect(),
            arrival: (a, [b[0] - a[0], b[1] - a[1], b[2] - a[2]]),
            floor: world.origin[2],
            top: world.origin[2] + height,
        }
    }

    fn riser(&self) -> f64 {
        self.risers.iter().copied().fold(0.0, f64::max)
    }

    fn riser_spread(&self) -> f64 {
        self.riser() - self.risers.iter().copied().fold(f64::INFINITY, f64::min)
    }
}

/// A flight seen from its side: `k` treads from the height `z`, steps on a plate of [`WAIST`]. It stands on the floor, or begins at the
/// edge of a landing at `z` (`foot`: false); the landing that it leads to is a part of it, so deep (`up`).
fn flight(z: f64, k: usize, r: f64, g: f64, foot: bool, up: Option<f64>) -> Vec<[f64; 2]> {
    // the lower face runs under the inner corners of the steps
    let drop = WAIST * (r * r + g * g).sqrt() / g;
    let under = |z1: f64| (z1 - z + drop) * g / r;
    let mut out = if foot { vec![[0.0, z]] } else { vec![[0.0, z - WAIST]] };
    for i in 0..k {
        out.push([i as f64 * g, z + (i + 1) as f64 * r]);
        out.push([(i + 1) as f64 * g, z + (i + 1) as f64 * r]);
    }
    let end = [k as f64 * g, z + k as f64 * r];
    if let Some(deep) = up {
        // the plate meets the lower face of the landing behind the last riser
        let (top, low) = (end[1] + r, end[1] + r - WAIST);
        out.extend([[end[0], top], [end[0] + deep, top], [end[0] + deep, low], [under(low).min(end[0] + deep), low]]);
    } else {
        out.push([end[0], end[1] - drop]);
    }
    let low = if foot { z } else { z - WAIST };
    // a flight of a step or two is lower than its plate is thick
    out.push([under(low).min(out[out.len() - 1][0]), low]);
    out.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    // against the clock, as the profile of a body goes round
    out.reverse();
    out
}

fn lay_out(layout: &str, turn: f64, n: usize, h: f64, g: f64, w: f64, walking: f64) -> Plan {
    let r = h / n as f64;
    let gap = 0.1;
    let s = turn;
    let mut parts = Vec::new();
    let mut put = |z: f64, k: usize, up: Option<f64>, at: [f64; 2], along: [f64; 2]| {
        if k > 0 || up.is_some() {
            parts.push(json!({"side": flight(z, k, r, g, z == 0.0, up), "at": [at[0], at[1], 0.0], "along": along, "width": w}));
        }
    };
    let mut nosings = Vec::new();
    let mut landings = Vec::new();
    // the walking line is `walking` from the inner edge (the side the stair turns to); a straight stair: the middle
    let wl = if layout == "straight" { 0.0 } else { s * (w / 2.0 - walking.min(w / 2.0)) };
    let first = match layout {
        "straight" => n,
        _ => n / 2,
    };
    for i in 1..first {
        let z = i as f64 * r;
        nosings.push([(i as f64 - 1.0) * g, wl, z]);
    }
    let x_end = (first as f64 - 1.0) * g;
    put(0.0, first - 1, (layout != "straight").then_some(w), [0.0, 0.0], [1.0, 0.0]);
    let (arrival, plan) = match layout {
        "straight" => (([x_end, 0.0, h], [1.0, 0.0, 0.0]), [0.0, x_end, -w / 2.0, w / 2.0]),
        "l" => {
            let zl = first as f64 * r;
            landings.push(w);
            let second = n - first;
            let xc = x_end + w / 2.0;
            put(zl, second - 1, None, [xc, s * w / 2.0], [0.0, s]);
            for j in 1..second {
                let z = zl + j as f64 * r;
                nosings.push([xc - wl * s * s, s * (w / 2.0 + (j as f64 - 1.0) * g), z]);
            }
            let y_end = s * (w / 2.0 + (second as f64 - 1.0) * g);
            let (y0, y1) = if s > 0.0 { (-w / 2.0, y_end) } else { (y_end, w / 2.0) };
            (([xc, y_end, h], [0.0, s, 0.0]), [0.0, x_end + w, y0, y1])
        }
        _ => {
            let zl = first as f64 * r;
            let span = 2.0 * w + gap;
            landings.push(w);
            let second = n - first;
            let yc = s * (w + gap);
            put(zl, second - 1, None, [x_end, yc], [-1.0, 0.0]);
            // the rest of the landing, before the second flight and between the two
            let low = WAIST.min(zl);
            parts.push(json!({"box": [w, w + gap, low], "at": [x_end + w / 2.0, s * (w + gap / 2.0), zl - low]}));
            for j in 1..second {
                let z = zl + j as f64 * r;
                nosings.push([x_end - (j as f64 - 1.0) * g, yc - wl, z]);
            }
            let x_back = x_end - (second as f64 - 1.0) * g;
            let (y0, y1) = if s > 0.0 { (-w / 2.0, span - w / 2.0) } else { (-(span - w / 2.0), w / 2.0) };
            (([x_back, yc, h], [-1.0, 0.0, 0.0]), [x_back.min(0.0), x_end + w, y0, y1])
        }
    };
    Plan { layout: layout.into(), turn, risers: n, first, riser: r, going: g, width: w, walking, parts, nosings, arrival, plan, landings }
}

/// What a request asks of a stair, filled from the norms.
struct Ask {
    layout: String,
    turn: f64,
    risers: Option<usize>,
    going: Option<f64>,
    width: f64,
    height: f64,
    norms: Option<String>,
    walking: f64,
}

/// The number of risers and the going for a height under the norms (or the request): the fewest risers no higher than
/// `max_riser` for which a going meets `min_going`, the slope and the step rule (`2r + g` within `step_rule`, the
/// going nearest to `step_target`, rounded up to 5 mm). Without norms: the step rule alone, risers up to 0.18 m.
fn choose(a: &Ask, t: Option<&J>) -> (usize, f64) {
    let max_r = t.and_then(|t| tget(t, "max_riser")).unwrap_or(0.18);
    let min_n = t.and_then(|t| t.get("min_risers").and_then(|x| x.as_u64())).unwrap_or(2) as usize;
    let rule = &rules()["step_rule"];
    let (lo, hi) = (rule[0].as_f64().unwrap_or(0.60), rule[1].as_f64().unwrap_or(0.64));
    let aim = rules()["step_target"].as_f64().unwrap_or(0.63);
    let up5 = |g: f64| ((g * 200.0) - 1e-9).ceil() / 200.0;
    let going_for = |r: f64| -> Option<f64> {
        let mut g_lo = lo - 2.0 * r;
        if let Some(mg) = t.and_then(|t| tget(t, "min_going")) {
            g_lo = g_lo.max(mg);
        }
        if let Some(sl) = t.and_then(|t| tget(t, "max_slope")) {
            g_lo = g_lo.max(r / sl);
        }
        let g_hi = hi - 2.0 * r;
        let g = up5((aim - 2.0 * r).max(g_lo));
        if g <= g_hi + 1e-9 {
            Some(g)
        } else if up5(g_lo) <= g_hi + 1e-9 {
            Some(up5(g_lo))
        } else {
            None
        }
    };
    if let Some(n) = a.risers {
        let r = a.height / n as f64;
        return (n, a.going.or_else(|| going_for(r)).unwrap_or_else(|| up5((aim - 2.0 * r).max(0.22))));
    }
    let first = ((a.height / max_r - 1e-9).ceil() as usize).max(min_n).max(2);
    for n in first..=60 {
        let r = a.height / n as f64;
        if let Some(g) = a.going.or_else(|| going_for(r)) {
            return (n, g);
        }
    }
    let r = a.height / first as f64;
    (first, a.going.unwrap_or_else(|| up5((aim - 2.0 * r).max(0.22))))
}

/// The norms a plan breaks: (key, value, limit).
fn broken(p: &Plan, t: &J) -> Vec<J> {
    let here = ifc::geometry::Transform { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], UP], origin: [0.0; 3] };
    misses(&Numbers::of(p, &here), t)
}

fn misses(p: &Numbers, t: &J) -> Vec<J> {
    let riser = p.riser();
    let mut out = Vec::new();
    let mut check = |k: &str, v: f64, ok: bool, limit: f64| {
        if !ok {
            out.push(json!({"target": k, "value": (v * 10000.0).round() / 10000.0, "limit": limit}));
        }
    };
    if let Some(x) = tget(t, "max_riser") {
        check("max_riser", riser, riser <= x + EDGE, x);
    }
    if let Some(x) = tget(t, "min_going") {
        check("min_going", p.going, p.going >= x - EDGE, x);
    }
    if let Some(x) = tget(t, "min_width") {
        check("min_width", p.width, p.width >= x - EDGE, x);
    }
    if let Some(x) = tget(t, "max_slope") {
        check("max_slope", riser / p.going, riser / p.going <= x + 1e-3, x);
    }
    if let Some(x) = tget(t, "max_flight_rise") {
        check("max_flight_rise", p.flight_rise, p.flight_rise <= x + EDGE, x);
    }
    if let Some(x) = tget(t, "max_riser_spread") {
        check("max_riser_spread", p.riser_spread(), p.riser_spread() <= x + EDGE, x);
    }
    out
}

fn ask_of(m: &Model, schema: &Schema, p: &J, old: Option<EntityId>, storey: Option<EntityId>) -> Result<Ask, ApiErr> {
    let prev = |k: &str| old.and_then(|o| super::ifc_mep::prop_real(m, schema, o, STAIR_SET, k));
    let prev_t = |k: &str| old.and_then(|o| prop_text(m, schema, o, STAIR_SET, k));
    let layout = p.get("layout").and_then(|x| x.as_str()).map(str::to_string).or_else(|| prev_t("Layout")).unwrap_or_else(|| "straight".into());
    if !matches!(layout.as_str(), "straight" | "l" | "u") {
        return Err(Refusal::bad("param_bad_value", format!("\"layout\" is straight, l or u, not {layout}")).param("layout").into());
    }
    let turn = match p.get("turn").and_then(|x| x.as_str()).map(str::to_string).or_else(|| prev_t("Turn")).as_deref() {
        Some("right") => -1.0,
        _ => 1.0,
    };
    let norms_name = p.get("norms").and_then(|x| x.as_str()).map(str::to_string).or_else(|| prev_t("Norms"));
    if let Some(nm) = &norms_name {
        if norms(nm).is_none() {
            return Err(Refusal::bad("param_bad_value", format!("\"norms\" is th or ru, not {nm}")).param("norms").into());
        }
    }
    let t = norms_name.as_deref().and_then(norms);
    let height = match num(p, "height")? {
        Some(h) if h > 0.0 => h,
        _ => storey_height(m, storey).or_else(|| prev("Height")).unwrap_or(3.0),
    };
    let width = num(p, "width")?.or_else(|| prev("Width")).unwrap_or_else(|| t.and_then(|t| tget(t, "min_width")).map(|w| w.max(0.9)).unwrap_or(1.0));
    let risers = p.get("risers").and_then(|x| x.as_u64()).map(|x| x as usize);
    if risers.is_some_and(|n| !(2..=60).contains(&n)) {
        return Err(Refusal::bad("param_out_of_range", "\"risers\" is 2..60").param("risers").into());
    }
    let walking = num(p, "walking_line")?.unwrap_or_else(|| rules()["walking_line"].as_f64().unwrap_or(0.305));
    Ok(Ask { layout, turn, risers, going: num(p, "going")?, width, height, norms: norms_name, walking })
}

/// The height from a storey's floor to the next storey up.
fn storey_height(m: &Model, storey: Option<EntityId>) -> Option<f64> {
    let units = ifc::geometry::units::resolve(m).ok()?;
    let s = storey?;
    let z = ifc::product_world_transform(m, &units, s).ok()?.origin[2];
    m.ids_of_type("IFCBUILDINGSTOREY")
        .iter()
        .filter_map(|o| ifc::product_world_transform(m, &units, *o).ok().map(|w| w.origin[2]))
        .filter(|e| *e > z + 0.5)
        .fold(None, |a: Option<f64>, e| Some(a.map_or(e - z, |a| a.min(e - z))))
}

fn props(id: EntityId, p: &Plan, a: &Ask) -> Vec<(EntityId, String, String, J, Option<&'static str>)> {
    let one = |k: &str, v: J, ty: &'static str| (id, STAIR_SET.to_string(), k.to_string(), v, Some(ty));
    let mut v = vec![
        one("Layout", json!(p.layout), "IFCLABEL"),
        one("Turn", json!(if p.turn > 0.0 { "left" } else { "right" }), "IFCLABEL"),
        one("NumberOfRiser", json!(p.risers), "IFCCOUNTMEASURE"),
        one("NumberOfTreads", json!(p.treads()), "IFCCOUNTMEASURE"),
        one("RiserHeight", json!(p.riser), "IFCPOSITIVELENGTHMEASURE"),
        one("TreadLength", json!(p.going), "IFCPOSITIVELENGTHMEASURE"),
        one("WalkingLineOffset", json!(p.walking), "IFCPOSITIVELENGTHMEASURE"),
        one("NosingLength", json!(0.0), "IFCLENGTHMEASURE"),
        one("WaistThickness", json!(WAIST), "IFCPOSITIVELENGTHMEASURE"),
        one("Width", json!(p.width), "IFCPOSITIVELENGTHMEASURE"),
        one("Height", json!(a.height), "IFCPOSITIVELENGTHMEASURE"),
    ];
    if let Some(n) = &a.norms {
        v.push(one("Norms", json!(n), "IFCLABEL"));
    }
    v
}

fn predefined(layout: &str) -> &'static str {
    match layout {
        "l" => "QUARTER_TURN_STAIR",
        "u" => "HALF_TURN_STAIR",
        _ => "STRAIGHT_RUN_STAIR",
    }
}

/// The alternatives of a stair that does not fit: other layouts, one riser less, the least going.
fn alternatives(a: &Ask, t: Option<&J>, max_l: f64, max_w: f64) -> Vec<J> {
    let mut out = Vec::new();
    for lay in ["straight", "l", "u"] {
        for (what, risers, going) in [("layout", None, None), ("fewer risers", Some(-1i64), None), ("least going", None, t.and_then(|t| tget(t, "min_going")))] {
            let mut b = Ask { layout: lay.into(), turn: a.turn, risers: a.risers, going: going.or(a.going), width: a.width, height: a.height, norms: a.norms.clone(), walking: a.walking };
            let (n0, _) = choose(&b, t);
            if let Some(d) = risers {
                b.risers = Some(((n0 as i64) + d).max(2) as usize);
            }
            let (n, g) = choose(&b, t);
            let p = lay_out(lay, a.turn, n, a.height, g, a.width, a.walking);
            if p.length() <= max_l + 1e-9 && p.breadth() <= max_w + 1e-9 {
                out.push(json!({
                    "change": what, "layout": lay, "risers": n, "riser": (p.riser * 10000.0).round() / 10000.0, "going": g,
                    "length": (p.length() * 1000.0).round() / 1000.0, "breadth": (p.breadth() * 1000.0).round() / 1000.0,
                    "breaks": t.map(|t| broken(&p, t)).unwrap_or_default(),
                    "params": {"layout": lay, "risers": n, "going": g},
                }));
            }
        }
    }
    out.sort_by_key(|x| x["breaks"].as_array().map(|a| a.len()).unwrap_or(0));
    out.dedup_by(|a, b| a["layout"] == b["layout"] && a["risers"] == b["risers"] && a["going"] == b["going"]);
    out.truncate(4);
    out
}

/// Lays out what is asked and refuses what does not fit.
fn plan_for(a: &Ask, p: &J) -> Result<Plan, ApiErr> {
    let t = a.norms.as_deref().and_then(norms);
    let (n, g) = choose(a, t);
    let plan = lay_out(&a.layout, a.turn, n, a.height, g, a.width, a.walking);
    let (max_l, max_w) = (num(p, "max_length")?.unwrap_or(f64::INFINITY), num(p, "max_width")?.unwrap_or(f64::INFINITY));
    if plan.length() > max_l + 1e-9 || plan.breadth() > max_w + 1e-9 {
        let alt = alternatives(a, t, max_l, max_w);
        return Err(Refusal::bad(
            "stair_does_not_fit",
            format!(
                "the stair takes {:.2} x {:.2} m in plan; the place is {} x {} m",
                plan.length(),
                plan.breadth(),
                if max_l.is_finite() { format!("{max_l:.2}") } else { "any".into() },
                if max_w.is_finite() { format!("{max_w:.2}") } else { "any".into() }
            ),
        )
        .details(json!({"length": plan.length(), "breadth": plan.breadth(), "alternatives": alt}))
        .into());
    }
    Ok(plan)
}

fn boxes_json(p: &Plan) -> J {
    json!(p.parts)
}

/// The `stair` preset: a stair laid out from `start` towards `end` (or `rotation`).
pub(super) fn create(m: &mut Model, schema: &'static Schema, p: &J, item: &super::ifc_palette::Item, t: &mut Touched) -> Result<(), ApiErr> {
    let start = p.get("start").or_else(|| p.get("at")).and_then(|x| x.as_array()).map(|a| [a.first().and_then(|x| x.as_f64()).unwrap_or(0.0), a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0)]).unwrap_or([0.0, 0.0]);
    let rot = match p.get("end").and_then(|x| x.as_array()) {
        Some(e) => {
            let (ex, ey) = (e.first().and_then(|x| x.as_f64()).unwrap_or(1.0), e.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0));
            (ey - start[1]).atan2(ex - start[0]).to_degrees()
        }
        None => num(p, "rotation")?.unwrap_or(0.0),
    };
    let site = super::ifc_author::site(m, schema, p, "storey", false)?;
    let storey = Some(site.container).filter(|c| is_a(m, schema, *c, "IfcBuildingStorey"));
    let mut q = p.clone();
    if q.get("width").is_none() {
        q["width"] = json!(item.width);
    }
    if q.get("risers").is_none() && q.get("steps").is_some() {
        q["risers"] = q["steps"].clone();
    }
    let a = ask_of(m, schema, &q, None, storey)?;
    let plan = plan_for(&a, &q)?;
    let mut req = json!({
        "class": item.class, "predefined_type": predefined(&plan.layout), "name": p.get("name").cloned().unwrap_or(json!(item.label_en)),
        "shape": {"boxes": boxes_json(&plan)}, "at": start, "rotation": rot,
    });
    if let Some(s) = p.get("storey") {
        req["storey"] = s.clone();
    }
    super::ifc_mep::run(m, schema, "add_element", None, &req, t)?;
    let id = t.info.get("guid").and_then(|g| g.as_str()).and_then(|g| find_guid(m, g).ok()).ok_or_else(|| err("internal", "the stair was not made"))?;
    write_props(m, schema, props(id, &plan, &a), t)?;
    put_standard(m, schema, id, &plan);
    remake_openings(m, schema, id, t)?;
    t.info.insert("measure".into(), measure(m, schema, id, a.norms.as_deref())?);
    Ok(())
}

fn put_standard(m: &mut Model, schema: &'static Schema, id: EntityId, p: &Plan) {
    let vals = [
        ("NumberOfRiser", json!(p.risers)),
        ("NumberOfTreads", json!(p.treads())),
        ("RiserHeight", json!(p.riser)),
        ("TreadLength", json!(p.going)),
        ("WalkingLineOffset", json!(p.walking)),
    ];
    let mut scratch = Touched::default();
    for (k, v) in vals {
        let _ = super::ifc_standard::put(m, schema, id, "Pset_StairCommon", k, &v, None, &mut scratch);
    }
}

/// `stair_fit` on a stair.
pub(super) fn stair_fit(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_a(m, schema, target, "IfcStair") {
        return Err(Refusal::bad("param_bad_value", "stair_fit works on a stair (IfcStair)").into());
    }
    let storey = container_of(m, schema, target);
    let a = ask_of(m, schema, p, Some(target), storey)?;
    let plan = plan_for(&a, p)?;
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = ifc::product_world_transform(m, &units, target).map_err(|e| err("model_broken", format!("placement: {e}")))?;
    let rot = world.basis[0][1].atan2(world.basis[0][0]).to_degrees();
    // a new body made as a stair beside, then given to this one; the helper goes
    let mut req = json!({"class": "IfcStair", "shape": {"boxes": boxes_json(&plan)}, "at": [world.origin[0], world.origin[1]], "rotation": rot});
    if let Some(s) = storey.and_then(|s| guid(m, schema, s)) {
        req["storey"] = json!(s);
    }
    let mut scratch = Touched::default();
    super::ifc_mep::run(m, schema, "add_element", None, &req, &mut scratch)?;
    let helper = scratch.info.get("guid").and_then(|g| g.as_str()).and_then(|g| find_guid(m, g).ok()).ok_or_else(|| err("internal", "the stair body was not made"))?;
    let rep = |m: &Model, id: EntityId| ifc::attribute_slot(schema, &m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default(), "Representation").map(|s| s.index).ok();
    if let (Some(sa), Some(sb)) = (rep(m, target), rep(m, helper)) {
        let new_rep = m.get(helper).and_then(|e| e.attributes.get(sb)).cloned().unwrap_or(IV::Null);
        let old_rep = m.get(target).and_then(|e| e.attributes.get(sa)).cloned().unwrap_or(IV::Null);
        m.set_attribute(target, sa, new_rep);
        m.set_attribute(helper, sb, old_rep);
    }
    let mut gone = Vec::new();
    cascade_remove(m, schema, helper, &mut gone)?;
    if let Ok(slot) = ifc::attribute_slot(schema, "IfcStair", "PredefinedType") {
        m.set_attribute(target, slot.index, IV::Enum(predefined(&plan.layout).into()));
    }
    write_props(m, schema, props(target, &plan, &a), t)?;
    put_standard(m, schema, target, &plan);
    remake_openings(m, schema, target, t)?;
    t.info.insert("measure".into(), measure(m, schema, target, a.norms.as_deref())?);
    t.info.insert("layout".into(), json!(plan.layout));
    Ok(())
}

/// The plan of a stair of SikkatuCAD, from its numbers.
fn plan_of(m: &Model, schema: &Schema, id: EntityId) -> Option<Plan> {
    let r = |k: &str| super::ifc_mep::prop_real(m, schema, id, STAIR_SET, k);
    let n = r("NumberOfRiser")?.round() as usize;
    let h = r("Height")?;
    let layout = prop_text(m, schema, id, STAIR_SET, "Layout").unwrap_or_else(|| "straight".into());
    let turn = if prop_text(m, schema, id, STAIR_SET, "Turn").as_deref() == Some("right") { -1.0 } else { 1.0 };
    Some(lay_out(&layout, turn, n.max(2), h, r("TreadLength")?, r("Width")?, r("WalkingLineOffset").unwrap_or(0.305)))
}

/// The obstacles over a stair: slabs, beams, other stairs and their flights, ducts, roofs; each with the boxes of its
/// openings (the bodies are whole: a ray through an opening goes on).
fn obstacles(m: &Model, schema: &Schema, stair: EntityId) -> Vec<(super::ifc_penetration::Body, Vec<super::ifc_penetration::Body>)> {
    let mut ids = Vec::new();
    for c in ["IfcSlab", "IfcBeam", "IfcStair", "IfcStairFlight", "IfcDuctSegment", "IfcRoof", "IfcCovering"] {
        if schema.entity(c).is_some() {
            ids.extend(super::ifc_penetration::ids_of(m, schema, c));
        }
    }
    let own = super::ifc_stair_body::with_parts(m, schema, stair);
    ids.retain(|x| !own.contains(x));
    bodies(m, &ids, true)
        .into_iter()
        .map(|b| {
            let holes = bodies(m, &ifc::openings_of(m, schema, b.id).unwrap_or_default(), false);
            (b, holes)
        })
        .collect()
}

fn in_box(b: &super::ifc_penetration::Body, p: V3) -> bool {
    let l = b.local(p);
    (0..3).all(|k| l[k] >= b.local_lo[k] - 1e-6 && l[k] <= b.local_hi[k] + 1e-6)
}

/// `stair_measure`.
pub(super) fn op_measure(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let g = v.get("target").or_else(|| v.get("guid")).and_then(|x| x.as_str()).ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "\"target\" is the GlobalId of a stair").param("target")))?;
    let id = find_guid(m, g)?;
    measure(m, schema, id, v.get("norms").and_then(|x| x.as_str()))
}

/// The numbers of a stair: those it keeps itself, or those of its body.
fn numbers_of(m: &Model, schema: &Schema, id: EntityId) -> Result<Result<Numbers, &'static str>, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    if let Some(p) = plan_of(m, schema, id) {
        let world = ifc::product_world_transform(m, &units, id).map_err(|e| err("model_broken", format!("placement: {e}")))?;
        return Ok(Ok(Numbers::of(&p, &world)));
    }
    let floors: Vec<f64> =
        m.ids_of_type("IFCBUILDINGSTOREY").iter().filter_map(|s| ifc::product_world_transform(m, &units, *s).ok()).map(|w| w.origin[2]).collect();
    Ok(super::ifc_stair_body::read(m, schema, id, &floors))
}

fn measure(m: &Model, schema: &Schema, id: EntityId, norms_name: Option<&str>) -> Result<J, ApiErr> {
    let p = match numbers_of(m, schema, id)? {
        Ok(p) => p,
        Err(why) => return Ok(json!({"guid": guid(m, schema, id), "measured": false, "why": why})),
    };
    let obs = obstacles(m, schema, id);
    let t = norms_name.map(str::to_string).or_else(|| prop_text(m, schema, id, STAIR_SET, "Norms"));
    let targets = t.as_deref().and_then(norms);
    // the slab of the storey above is "over the flight" where it leaves less headroom than the norms (or 2 m)
    let need = targets.and_then(|tg| tget(tg, "min_headroom")).unwrap_or(2.0);
    // the headroom over each nosing
    let mut least: Option<(f64, V3, Option<String>)> = None;
    let mut slab_over_flight = false;
    for w in p.nosings.iter().copied() {
        let mut hit: Option<(f64, EntityId)> = None;
        for (b, holes) in &obs {
            for tri in &b.tris {
                if let Some(tt) = ray_triangle(w, UP, tri) {
                    let at = [w[0], w[1], w[2] + tt];
                    if tt > 1e-4 && hit.is_none_or(|h| tt < h.0) && !holes.iter().any(|h| in_box(h, at)) {
                        hit = Some((tt, b.id));
                    }
                }
            }
        }
        if let Some((d, by)) = hit {
            // a slab right at the level of the storey above, over the flight: no opening there
            if is_a(m, schema, by, "IfcSlab") && (w[2] + d - p.top).abs() < 0.4 && d < need - 1e-9 {
                slab_over_flight = true;
            }
            if least.as_ref().is_none_or(|l| d < l.0) {
                least = Some((d, w, guid(m, schema, by)));
            }
        }
    }
    // the arrival: a zone as deep as the stair is wide in front of the top step
    let (a0, dir) = p.arrival;
    let across = [-dir[1], dir[0], 0.0];
    let corner = |s: f64, q: f64| [a0[0] + dir[0] * s + across[0] * q, a0[1] + dir[1] * s + across[1] * q, a0[2] + 0.05];
    let zone: Vec<V3> = [corner(0.05, -p.width / 2.0), corner(p.width, -p.width / 2.0), corner(p.width, p.width / 2.0), corner(0.05, p.width / 2.0)].to_vec();
    let (zx0, zx1) = (zone.iter().map(|c| c[0]).fold(f64::INFINITY, f64::min), zone.iter().map(|c| c[0]).fold(f64::NEG_INFINITY, f64::max));
    let (zy0, zy1) = (zone.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min), zone.iter().map(|c| c[1]).fold(f64::NEG_INFINITY, f64::max));
    let (zz0, zz1) = (zone[0][2], zone[0][2] + 1.8);
    let mut blockers = Vec::new();
    let mut cand = Vec::new();
    for c in ["IfcWall", "IfcColumn", "IfcFurnishingElement", "IfcFurniture", "IfcDistributionElement", "IfcBuildingElementProxy", "IfcRailing"] {
        if schema.entity(c).is_some() {
            cand.extend(super::ifc_penetration::ids_of(m, schema, c));
        }
    }
    for b in bodies(m, &cand, false) {
        let inset = 0.01;
        if b.lo[0] < zx1 - inset && b.hi[0] > zx0 + inset && b.lo[1] < zy1 - inset && b.hi[1] > zy0 + inset && b.lo[2] < zz1 && b.hi[2] > zz0 {
            if let Some(g) = guid(m, schema, b.id) {
                blockers.push(g);
            }
        }
    }
    let has_upper = upper_storey(m, id, p.top).is_some();
    let r4 = |x: f64| (x * 10000.0).round() / 10000.0;
    let mut out = json!({
        "guid": guid(m, schema, id),
        "measured": true,
        "from": p.from,
        "layout": p.layout,
        "risers": p.risers.len(),
        "treads": p.treads,
        "riser_heights": p.risers.iter().map(|h| r4(*h)).collect::<Vec<_>>(),
        "riser_spread": r4(p.riser_spread()),
        "going": r4(p.going),
        "going_spread": r4(p.going_spread),
        "walking_line": p.walking,
        "width": r4(p.width),
        "landings": p.landings.iter().map(|l| r4(*l)).collect::<Vec<_>>(),
        "plan": {"length": r4(p.length), "breadth": r4(p.breadth)},
        "height": r4(p.top - p.floor),
        "headroom": least.as_ref().map(|l| json!({"least": r4(l.0), "at": [r4(l.1[0]), r4(l.1[1]), r4(l.1[2])], "under": l.2})).unwrap_or(J::Null),
        "arrival": {"free": blockers.is_empty(), "blocked_by": blockers, "storey_above": has_upper, "slab_opening": has_upper && !slab_over_flight},
    });
    match targets {
        None => {
            out["targets_not_set"] = json!(true);
        }
        Some(tg) => {
            let mut bad = misses(&p, tg);
            if let (Some(min_h), Some(l)) = (tget(tg, "min_headroom"), least.as_ref()) {
                if l.0 < min_h - 1e-9 {
                    bad.push(json!({"target": "min_headroom", "value": r4(l.0), "limit": min_h}));
                }
            }
            out["norms"] = json!(t);
            out["not_met"] = json!(bad);
        }
    }
    Ok(out)
}

/// The storey whose floor is at `z` (within 10 cm), other than the stair's own.
fn upper_storey(m: &Model, stair: EntityId, z: f64) -> Option<EntityId> {
    let units = ifc::geometry::units::resolve(m).ok()?;
    let _ = stair;
    m.ids_of_type("IFCBUILDINGSTOREY").iter().copied().find(|s| ifc::product_world_transform(m, &units, *s).ok().is_some_and(|w| (w.origin[2] - z).abs() < 0.1))
}

/// The openings a stair cut: made again (its slab above, by the plan of the flights plus the gap).
fn remake_openings(m: &mut Model, schema: &'static Schema, stair: EntityId, t: &mut Touched) -> Result<(), ApiErr> {
    let sg = guid(m, schema, stair).unwrap_or_default();
    // the old ones go
    let old: Vec<EntityId> = m
        .ids_of_type("IFCOPENINGELEMENT")
        .iter()
        .copied()
        .filter(|o| prop_text(m, schema, *o, AUTO_SET, "Source").as_deref() == Some("stair") && prop_text(m, schema, *o, AUTO_SET, "From").as_deref() == Some(sg.as_str()))
        .collect();
    for o in old {
        let mut gone = Vec::new();
        cascade_remove(m, schema, o, &mut gone)?;
        for g in gone {
            if !t.deleted.contains(&g) {
                t.deleted.push(g);
            }
        }
    }
    let Some(p) = plan_of(m, schema, stair) else { return Ok(()) };
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = ifc::product_world_transform(m, &units, stair).map_err(|e| err("model_broken", format!("placement: {e}")))?;
    let top = world.origin[2] + p.risers as f64 * p.riser;
    if upper_storey(m, stair, top).is_none() {
        return Ok(());
    }
    // as long as the headroom of the norms needs: every tread whose nosing is nearer than the headroom to the underside
    // of the slab (and the arrival) is under the opening; without norms, the whole plan of the stair
    let min_head = prop_text(m, schema, stair, STAIR_SET, "Norms").as_deref().and_then(norms).and_then(|t| tget(t, "min_headroom"));
    let slab_under = bodies(m, &super::ifc_penetration::ids_of(m, schema, "IfcSlab"), false)
        .into_iter()
        .filter(|b| b.lo[2] < top + 0.05 && b.hi[2] > top - 0.6)
        .map(|b| b.lo[2])
        .fold(f64::INFINITY, f64::min);
    let [mut x0, mut x1, mut y0, mut y1] = p.plan;
    if let (Some(h), true) = (min_head, slab_under.is_finite()) {
        let zb = slab_under - world.origin[2];
        let (a, d) = p.arrival;
        let mut pts: Vec<[f64; 2]> = vec![[a[0], a[1]]];
        let half = p.width / 2.0;
        for (i, n) in p.nosings.iter().enumerate() {
            if zb - n[2] < h {
                // the tread from this nosing up to the next one, the whole width
                let next = p.nosings.get(i + 1).copied().unwrap_or(a);
                let along = [next[0] - n[0], next[1] - n[1]];
                let l = (along[0] * along[0] + along[1] * along[1]).sqrt().max(1e-9);
                let side = [-along[1] / l * half, along[0] / l * half];
                // the walking line is off the middle in a turning stair: from the middle of the flight
                let mid = [n[0], n[1]];
                for q in [mid, [next[0], next[1]]] {
                    pts.push([q[0] + side[0] * 2.0, q[1] + side[1] * 2.0]);
                    pts.push([q[0] - side[0] * 2.0, q[1] - side[1] * 2.0]);
                }
            }
        }
        let _ = d;
        if pts.len() > 1 {
            let clamp = |v: f64, a: f64, b: f64| v.max(a).min(b);
            let (px0, px1) = (pts.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min), pts.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max));
            let (py0, py1) = (pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min), pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max));
            let (nx0, nx1, ny0, ny1) = (clamp(px0, x0, x1), clamp(px1, x0, x1), clamp(py0, y0, y1), clamp(py1, y0, y1));
            if nx1 - nx0 > 0.05 && ny1 - ny0 > 0.05 {
                x0 = nx0;
                x1 = nx1;
                y0 = ny0;
                y1 = ny1;
            }
        }
    }
    let (lx, ly) = (x1 - x0, y1 - y0);
    let centre = apply_pt(&world, [(x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0]);
    let xdir = [world.basis[0][0], world.basis[0][1], 0.0];
    // the slabs at the level above whose plan meets the stair's
    let slabs: Vec<EntityId> = super::ifc_penetration::ids_of(m, schema, "IfcSlab")
        .into_iter()
        .filter(|s| prop_text(m, schema, *s, AUTO_SET, "Source").as_deref() != Some("room_covering"))
        .collect();
    let half = (lx.hypot(ly)) / 2.0;
    let mut made = 0;
    for b in bodies(m, &slabs, false) {
        if !(b.lo[2] < top + 0.05 && b.hi[2] > top - 0.6) {
            continue;
        }
        if b.hi[0] < centre[0] - half || b.lo[0] > centre[0] + half || b.hi[1] < centre[1] - half || b.lo[1] > centre[1] + half {
            continue;
        }
        let s = host_site(m, schema, b.id)?;
        let over = 0.02;
        let mut ops = Vec::new();
        let pl = placement(&mut ops, &s, [centre[0], centre[1], b.lo[2] - over], xdir, UP, s.placement)?;
        let mut attrs = named(&[("Name", IV::Text("Stair opening".into())), ("ObjectPlacement", r(pl))]);
        if ifc::attribute_slot(schema, "IfcOpeningElement", "PredefinedType").is_ok() {
            attrs.push(("PredefinedType".into(), IV::Enum("OPENING".into())));
        }
        if let Some(o) = s.owner {
            attrs.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcOpeningElement".into(), attributes: attrs });
        let open = ops.len() - 1;
        let prof = rect_profile(&mut ops, s.len(lx), s.len(ly), 0.0, 0.0);
        let solid = extrude(&mut ops, prof, s.len(b.hi[2] - b.lo[2] + 2.0 * over));
        super::ifc_author::body(&mut ops, &s, solid, open);
        let mut voids = named(&[("RelatingBuildingElement", IV::Ref(b.id)), ("RelatedOpeningElement", r(open))]);
        if let Some(o) = s.owner {
            voids.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcRelVoidsElement".into(), attributes: voids });
        let out = run_batch(m, schema, &ops, open)?;
        let og = guid(m, schema, out.product).unwrap_or_default();
        write_props(
            m,
            schema,
            vec![
                (out.product, AUTO_SET.to_string(), "Source".to_string(), json!("stair"), Some("IFCLABEL")),
                (out.product, AUTO_SET.to_string(), "From".to_string(), json!(sg), Some("IFCTEXT")),
            ],
            t,
        )?;
        t.created.push(og);
        if let Some(g) = guid(m, schema, b.id) {
            if !t.changed.contains(&g) {
                t.changed.push(g);
            }
        }
        made += 1;
    }
    t.info.insert("slab_openings".into(), json!(made));
    Ok(())
}

/// After an edit: the openings of stairs that moved are made again; those of stairs that are gone go.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let moved: Vec<EntityId> = t
        .changed
        .iter()
        .filter_map(|g| find_guid(m, g).ok())
        .filter(|id| is_a(m, schema, *id, "IfcStair") && super::ifc_mep::prop_real(m, schema, *id, STAIR_SET, "NumberOfRiser").is_some())
        .collect();
    let orphans: Vec<EntityId> = m
        .ids_of_type("IFCOPENINGELEMENT")
        .iter()
        .copied()
        .filter(|o| prop_text(m, schema, *o, AUTO_SET, "Source").as_deref() == Some("stair"))
        .filter(|o| prop_text(m, schema, *o, AUTO_SET, "From").is_none_or(|g| find_guid(m, &g).is_err()))
        .collect();
    for o in orphans {
        let mut gone = Vec::new();
        cascade_remove(m, schema, o, &mut gone)?;
        t.deleted.extend(gone);
    }
    for s in moved {
        // the fit itself already made them
        if t.info.contains_key("measure") {
            continue;
        }
        remake_openings(m, schema, s, t)?;
    }
    Ok(())
}

/// For `model_check`: `stair_headroom` and `stair_arrival_blocked` of the stairs of SikkatuCAD.
pub(super) fn findings(m: &Model, schema: &Schema) -> Vec<(String, Vec<String>, String, V3)> {
    let mut out = Vec::new();
    for id in super::ifc_penetration::ids_of(m, schema, "IfcStair") {
        let Ok(r) = measure(m, schema, id, None) else { continue };
        if r["from"] != json!("numbers") {
            continue;
        }
        let g = guid(m, schema, id).unwrap_or_default();
        let at = |v: &J| -> V3 {
            let a = v.as_array().cloned().unwrap_or_default();
            [a.first().and_then(|x| x.as_f64()).unwrap_or(0.0), a.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0), a.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0)]
        };
        if let Some(nm) = r["not_met"].as_array().and_then(|a| a.iter().find(|x| x["target"] == "min_headroom")) {
            let mut guids = vec![g.clone()];
            if let Some(u) = r["headroom"]["under"].as_str() {
                guids.push(u.to_string());
            }
            out.push((
                "stair_headroom".into(),
                guids,
                format!("the headroom over the stair is {} m, the norm asks {} m", nm["value"], nm["limit"]),
                at(&r["headroom"]["at"]),
            ));
        }
        let arr = &r["arrival"];
        if arr["storey_above"] == json!(true) && (arr["free"] == json!(false) || arr["slab_opening"] == json!(false)) {
            let mut guids = vec![g.clone()];
            guids.extend(arr["blocked_by"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)));
            let why = if arr["free"] == json!(false) { "the arrival in front of the top step is taken" } else { "the slab above has no opening over the flight" };
            out.push(("stair_arrival_blocked".into(), guids, why.to_string(), at(&r["headroom"]["at"])));
        }
        let _ = attr_ref;
        let _ = relations_of;
    }
    out
}
