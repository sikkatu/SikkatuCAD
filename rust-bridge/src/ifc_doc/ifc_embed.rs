// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What is cast into concrete to fasten something to it afterwards: a plate with anchors, and anchor bolts.
//!
//! `add_embed {at, face?, plate?, anchors?, d?, length?, end?, bolt?, count?, spacing?, out?, turn?, exact?, name?}` sets one into the
//! open face of an element that is nearest to `at`: the plate flush with the concrete, its anchors square to it. It goes to
//! the nearest place where all of it is on the face, where the anchors are far enough from the edge of the concrete, and where
//! they pass between the bars; bars that were laid by a rule go round it instead. How long the anchors are follows from how
//! much concrete is behind the face. Nothing here reckons what an embedded part carries.
//!
//! A plate is an `IfcDiscreteAccessory` (`ANCHORPLATE`), a bolt an `IfcMechanicalFastener` (`ANCHORBOLT`). `SKT_Embed` says how it is
//! made, `SKT_Place` what it is in: it moves and is copied with it, and stays flush when the concrete gets thicker.
//!
//! The numbers stand in the methodical guide of the Ministry of Construction on embedded parts (2019, section 10), in the
//! recommendations on them of 1984 (5.5, table 5), and for the bolts in the guides to SNiP 2.09.03 and in GOST 24379.1-2012.

use std::collections::BTreeMap;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_bar_lay::Yard;
use super::ifc_bar_lie::{Cast, CAST};
use super::ifc_bar_region::{frame_of, Frame};
use super::ifc_edit::{find_guid, guid, num, place_delta, Touched};
use super::ifc_mep::{attr, name_of, write_props, Part};
use super::ifc_norm::Norm;
use super::ifc_penetration::{bodies, ids_of, prop_text};
use super::ifc_report::r3;
use super::ifc_skin::{cut, faces, neighbours, FINE, IP};
use super::ifc_takeoff::Reader;
use super::ApiErr;
use crate::refusal::Refusal;
use crate::solids::{add, cross, dot, inside, len, mul, sub, unit, Cube, Tri, P};

pub(super) const EMBED_SET: &str = "SKT_Embed";
const PLATE_CLASS: &str = "IfcDiscreteAccessory";
const BOLT_CLASS: &str = "IfcMechanicalFastener";
const UP: P = [0.0, 0.0, 1.0];
/// A place is looked for no further away than this, metres.
const AWAY: f64 = 1.0;
/// So far aside it goes for the sake of the bars alone, and so far when the bars could go aside as well.
const ASIDE: f64 = 0.15;
const LITTLE: f64 = 0.02;
/// A bar and an anchor that are drawn into one another by less than the 2 mm that `rebar_check` lets pass at both.
const HAND: f64 = 0.0035;
/// Places are whole centimetres from the corner of the face.
const GRID: f64 = 0.01;
/// Concrete over the end of an anchor (guide of 2019, 10.18).
const COVER: f64 = 0.03;
/// Steel, kilograms in a cubic metre.
const STEEL: f64 = 7850.0;
/// The thickness of a plate against the diameter of a ribbed anchor of A400 that is welded to it end on (1984, table 5).
const WELD: f64 = 0.65;
/// The lengths that bolts are made in, millimetres (GOST 24379.1-2012, table B.1).
const LENGTHS: &[f64] = &[300.0, 400.0, 500.0, 600.0, 710.0, 800.0, 900.0, 1000.0, 1120.0, 1250.0, 1320.0, 1400.0, 1500.0, 1600.0, 1700.0, 1800.0, 1900.0, 2000.0, 2120.0, 2240.0, 2300.0, 2360.0, 2500.0, 2650.0, 2800.0];
/// The plates of bolts: diameter of the thread, side, thickness, millimetres (the same, table 3).
const PLATES: &[(f64, f64, f64)] = &[(16.0, 65.0, 14.0), (20.0, 80.0, 16.0), (24.0, 100.0, 18.0), (30.0, 120.0, 20.0), (36.0, 150.0, 20.0)];
/// What bolts are made by.
const BOLT_STANDARD: &str = "ГОСТ 24379.1-2012";
const BOLTS: &[f64] = &[12.0, 16.0, 20.0, 24.0, 30.0, 36.0];
const ANCHORS: &[f64] = &[6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0];

/// How the far end of an anchor holds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum End {
    /// By its ribs alone.
    Plain,
    /// By a plate at its end: side and thickness, metres.
    Plate(f64, f64),
    /// Bent aside, so far from the axis.
    Bend(f64),
}

/// How an embedded part is made, metres.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Make {
    /// Along the face, up the face, and how thick; a bolt has none.
    pub plate: Option<P>,
    /// How many anchors along and up, and the ways between them.
    pub count: [usize; 2],
    pub gap: [f64; 2],
    pub d: f64,
    /// An anchor of a plate from the back of the plate, a bolt from the face of the concrete.
    pub long: f64,
    pub end: End,
    /// How far a bolt stands out of the concrete.
    pub out: f64,
    /// The steel of the plate, and that of the anchors.
    pub steel: [String; 2],
}

fn mm(x: f64) -> f64 {
    (x * 1000.0 * 10.0).round() / 10.0
}

/// Kilograms in a metre of a round bar.
fn metre(d: f64) -> f64 {
    std::f64::consts::PI / 4.0 * d * d * STEEL
}

impl Make {
    pub fn bolt(&self) -> bool {
        self.plate.is_none()
    }

    /// Where the anchors stand on the face, the first one lower left.
    pub fn places(&self) -> Vec<[f64; 2]> {
        let at = |i: usize, k: usize| (i as f64 - (self.count[k] - 1) as f64 / 2.0) * self.gap[k];
        (0..self.count[1]).flat_map(|j| (0..self.count[0]).map(move |i| [at(i, 0), at(j, 1)])).collect()
    }

    /// How deep the steel goes from the face of the concrete.
    pub fn deep(&self) -> f64 {
        self.plate.map_or(0.0, |p| p[2]) + self.long + if let End::Plate(_, t) = self.end { t } else { 0.0 }
    }

    /// The axes of its anchors in its own frame, the face at nothing and the concrete below it, and how thick each is.
    pub fn axes(&self) -> Vec<(Vec<P>, f64)> {
        let top = self.plate.map_or(self.out, |p| -p[2]);
        let bottom = self.plate.map_or(0.0, |p| -p[2]) - self.long;
        self.places().into_iter().map(|[x, y]| {
            let mut l = vec![[x, y, top], [x, y, bottom]];
            if let End::Bend(e) = self.end {
                l[1][2] += self.d / 2.0;
                l.push([x + e - self.d / 2.0, y, l[1][2]]);
            }
            (l, self.d)
        }).collect()
    }

    /// Its body as boxes and round bars.
    fn parts(&self) -> Vec<Part> {
        let mut out = Vec::new();
        if let Some([a, b, t]) = self.plate {
            out.push(Part::Box([a, b, t], [0.0, 0.0, -t]));
        }
        for (l, d) in self.axes() {
            let (p, q) = (l[0], l[1]);
            let low = if l.len() > 2 { d / 2.0 } else { 0.0 };
            out.push(Part::Cyl(d, p[2] - q[2] + low, [p[0], p[1], q[2] - low], UP));
            if let Some(r) = l.get(2) {
                out.push(Part::Cyl(d, r[0] - q[0], q, [1.0, 0.0, 0.0]));
            }
            if let End::Plate(s, t) = self.end {
                out.push(Part::Box([s, s, t], [p[0], p[1], q[2] - t]));
            }
        }
        out
    }

    /// The length of the bar that an anchor is made of.
    pub fn bar(&self) -> f64 {
        match self.end {
            // round a bend of one and a half diameters
            End::Bend(e) => self.out + self.long - self.d / 2.0 + e - self.d / 2.0 - (2.0 - std::f64::consts::FRAC_PI_2) * 1.5 * self.d,
            _ => self.long + self.out,
        }
    }

    /// Kilograms: the plate, one anchor, the plate at the end of an anchor.
    pub fn masses(&self) -> [f64; 3] {
        [self.plate.map_or(0.0, |p| p[0] * p[1] * p[2] * STEEL), self.bar() * metre(self.d), if let End::Plate(s, t) = self.end { s * s * t * STEEL } else { 0.0 }]
    }

    pub fn mass(&self) -> f64 {
        let [p, a, e] = self.masses();
        p + (a + e) * (self.count[0] * self.count[1]) as f64
    }

    /// Its description, which `read` understands.
    fn told(&self) -> String {
        let n = |x: f64| { let t = format!("{:.1}", x * 1000.0); t.strip_suffix(".0").map_or(t.clone(), str::to_string) };
        let end = match self.end { End::Plain => "plain".to_string(), End::Plate(s, t) => format!("plate {}x{}", n(s), n(t)), End::Bend(e) => format!("bend {}", n(e)) };
        let plate = self.plate.map_or("none".to_string(), |p| format!("{}x{}x{}", n(p[0]), n(p[1]), n(p[2])));
        format!("plate={plate}; anchors={}x{}; gap={}x{}; d={}; l={}; end={end}; out={}; steel={}, {}", self.count[0], self.count[1], n(self.gap[0]), n(self.gap[1]), n(self.d), n(self.long), n(self.out), self.steel[0], self.steel[1])
    }

    fn read(t: &str) -> Option<Make> {
        let of: BTreeMap<&str, &str> = t.split(';').filter_map(|p| p.trim().split_once('=')).collect();
        let list = |s: &str| -> Option<Vec<f64>> { s.split('x').map(|x| x.trim().parse::<f64>().ok().filter(|x| x.is_finite() && (0.0..1e5).contains(x))).collect() };
        let one = |k: &str| list(of.get(k)?)?.first().map(|x| x / 1000.0);
        let two = |k: &str| match list(of.get(k)?)?[..] { [a, b] => Some([a, b]), _ => None };
        let plate = match *of.get("plate")? { "none" => None, s => match list(s)?[..] { [a, b, t] => Some([a / 1000.0, b / 1000.0, t / 1000.0]), _ => return None } };
        let count = two("anchors")?.map(|x| x as usize);
        let end = match of.get("end")?.split_once(' ') {
            Some(("plate", s)) => match list(s)?[..] { [a, t] => End::Plate(a / 1000.0, t / 1000.0), _ => return None },
            Some(("bend", s)) => End::Bend(list(s)?.first()? / 1000.0),
            _ => End::Plain,
        };
        let steel = of.get("steel")?.split_once(',')?;
        let d = one("d")?;
        (d > 0.0 && count.iter().all(|n| (1..=20).contains(n))).then_some(())?;
        Some(Make { plate, count, gap: two("gap")?.map(|x| x / 1000.0), d, long: one("l")?, end, out: one("out").unwrap_or(0.0), steel: [steel.0.trim().to_string(), steel.1.trim().to_string()] })
    }

    /// What it is called: `150x150x8, 4 d10`, `M20x500`.
    fn called(&self) -> String {
        let n = |x: f64| format!("{:.0}", x * 1000.0);
        match self.plate {
            Some(p) => format!("Embedded plate {}x{}x{}, {} d{}", n(p[0]), n(p[1]), n(p[2]), self.count[0] * self.count[1], n(self.d)),
            None => format!("Anchor bolt M{}x{}", n(self.d), n(self.out + self.long)),
        }
    }
}

/// An embedded part in a model.
pub(crate) struct Embed {
    pub id: EntityId,
    pub guid: String,
    pub name: String,
    /// The mark that the model gives it.
    pub tag: Option<String>,
    /// Which of its kind it is, counted in the order they were made; parts that are alike share it.
    pub no: usize,
    pub bolt: bool,
    pub host: Option<EntityId>,
    /// The face of the concrete, `n` out of it; of what another program has made, its own frame.
    pub f: Frame,
    /// What another program has made says nothing of how.
    pub make: Option<Make>,
    pub tris: Vec<Tri>,
    pub mass: f64,
}

impl Embed {
    /// The axes of the anchors in the world.
    pub fn axes(&self) -> Vec<(Vec<P>, f64)> {
        self.make.iter().flat_map(Make::axes).map(|(l, d)| (l.into_iter().map(|p| self.f.from(p)).collect(), d)).collect()
    }

    /// The same with the plates at their ends.
    pub fn stretches(&self) -> Vec<(Vec<P>, f64)> {
        self.make.iter().flat_map(stretches).map(|(l, d)| (l.into_iter().map(|p| self.f.from(p)).collect(), d)).collect()
    }

    pub fn cube(&self) -> Cube {
        Cube::of(self.tris.iter().flatten().copied())
    }

    /// What a sheet says of its kind.
    pub fn kind(&self, mark: &str) -> crate::sheet::embeds::Kind {
        let of = |x: f64| x * 1000.0;
        let made = self.make.as_ref().filter(|m| !m.bolt()).map(|m| crate::sheet::embeds::Made {
            plate: m.plate.unwrap_or_default().map(of), places: m.places().into_iter().map(|p| p.map(of)).collect(), d: of(m.d), long: of(m.long),
            end: if let End::Plate(s, t) = m.end { Some([of(s), of(t)]) } else { None },
            by: super::ifc_bar_list::standard(&super::ifc_bar_list::grade(&m.steel[1])).unwrap_or("").into(), steel: m.steel.clone(), masses: m.masses(),
        });
        let standard = self.make.as_ref().filter(|m| m.bolt()).map(|m| [standard_of(m), BOLT_STANDARD.to_string()]);
        crate::sheet::embeds::Kind { mark: mark.into(), bolt: self.bolt, made, name: self.name.clone(), standard, count: 0, mass: self.mass }
    }

    /// The mark: what the model says, or letters and the number.
    pub fn mark(&self, lang: &str) -> String {
        let ru = crate::sheet::form::tongue(lang) == "ru";
        self.tag.clone().unwrap_or_else(|| format!("{}{}", match (ru, self.bolt) { (true, false) => "МН", (true, true) => "АБ", (false, false) => "EP", (false, true) => "AB" }, self.no))
    }
}

fn frame_at(m: &Model, units: &ifc::geometry::units::UnitScale, id: EntityId) -> Option<Frame> {
    let w = ifc::product_world_transform(m, units, id).ok()?;
    Some(Frame { o: w.origin, u: unit(w.basis[0])?, v: unit(w.basis[1])?, n: unit(w.basis[2])? })
}

/// Whether a model has anything that could be an embedded part. Cheap.
pub(super) fn any(m: &Model, schema: &Schema) -> bool {
    [PLATE_CLASS, BOLT_CLASS].iter().any(|c| !ids_of(m, schema, c).is_empty())
}

/// The embedded parts of a model: those that say so, and accessories and fasteners that lie in concrete. `casts`: the bodies of
/// concrete, or nothing where those that say what they are in are enough.
pub(super) fn embeds(m: &Model, schema: &Schema, casts: &[Cast]) -> Vec<Embed> {
    if !any(m, schema) {
        return Vec::new();
    }
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let ids: Vec<(EntityId, bool)> = [(PLATE_CLASS, false), (BOLT_CLASS, true)].iter().flat_map(|(c, b)| ids_of(m, schema, c).into_iter().map(move |id| (id, *b))).collect();
    let all: Vec<EntityId> = ids.iter().map(|x| x.0).collect();
    let mut out: Vec<Embed> = Vec::new();
    for b in bodies(m, &all, true) {
        let bolt = ids.iter().any(|x| x.0 == b.id && x.1);
        let make = prop_text(m, schema, b.id, EMBED_SET, "Make").and_then(|t| Make::read(&t));
        let said = prop_text(m, schema, b.id, super::ifc_mount::PLACE_SET, "Host").and_then(|g| find_guid(m, &g).ok());
        let cube = Cube { lo: b.lo, hi: b.hi };
        let host = said.or_else(|| {
            // of what another program has made: what its lowest places lie in
            let pts: Vec<P> = b.tris.iter().flatten().copied().step_by(1 + b.tris.len() * 3 / 60).collect();
            let near = casts.iter().filter(|c| c.solid.cube.meets(&cube));
            near.map(|c| (pts.iter().filter(|p| inside(**p, &c.solid)).count(), c.id)).filter(|x| 3 * x.0 > pts.len()).max_by_key(|x| x.0).map(|x| x.1)
        });
        if make.is_none() && host.is_none() {
            continue;
        }
        let Some(f) = frame_at(m, &units, b.id) else { continue };
        let volume = b.tris.iter().map(|t| dot(sub(t[0], b.lo), cross(sub(t[1], b.lo), sub(t[2], b.lo)))).sum::<f64>().abs() / 6.0;
        let text = |name: &str| attr(m, schema, b.id, name).and_then(|v| v.as_text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        out.push(Embed {
            id: b.id, guid: guid(m, schema, b.id).unwrap_or_default(), name: name_of(m, schema, b.id).unwrap_or_default(), tag: text("Tag"), no: 0, bolt, host, f,
            mass: make.as_ref().map_or(volume * STEEL, Make::mass), make, tris: b.tris,
        });
    }
    out.sort_by_key(|e| (e.bolt, e.id));
    // what is alike has one number
    let alike = |e: &Embed| e.make.as_ref().map_or_else(|| format!("{} {:.2}", e.name, e.mass), Make::told);
    let mut seen: [Vec<String>; 2] = Default::default();
    for e in &mut out {
        let list = &mut seen[e.bolt as usize];
        let t = alike(e);
        e.no = list.iter().position(|x| *x == t).unwrap_or_else(|| { list.push(t); list.len() - 1 }) + 1;
    }
    out
}

/// What the laying of bars keeps clear of: the anchors and the plates at their ends as stretches with their thickness.
pub(super) fn in_the_way(m: &Model, schema: &Schema) -> Vec<(Vec<P>, f64)> {
    if !any(m, schema) {
        return Vec::new();
    }
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let mut out = Vec::new();
    for id in [PLATE_CLASS, BOLT_CLASS].iter().flat_map(|c| ids_of(m, schema, c)) {
        let Some(make) = prop_text(m, schema, id, EMBED_SET, "Make").and_then(|t| Make::read(&t)) else { continue };
        let Some(f) = frame_at(m, &units, id) else { continue };
        out.extend(stretches(&make).into_iter().map(|(l, d)| (l.into_iter().map(|p| f.from(p)).collect::<Vec<P>>(), d)));
    }
    out
}

/// The same in the frame of the part.
fn stretches(make: &Make) -> Vec<(Vec<P>, f64)> {
    let mut out = make.axes();
    if let End::Plate(s, t) = make.end {
        for (l, _) in make.axes() {
            // a square plate by lines as thick as it is, so near to one another that no bar goes between them
            let c = [l[1][0], l[1][1], l[1][2] - t / 2.0];
            let far = (s - t) / 2.0;
            let n = (2.0 * far / (t + 0.005)).ceil().max(1.0) as usize;
            for k in 0..=n {
                let y = far * (2.0 * k as f64 / n as f64 - 1.0);
                out.push((vec![add(c, [-far, y, 0.0]), add(c, [far, y, 0.0])], t));
            }
        }
    }
    out
}

/// What of an embedded part a change of its host must be noticed by: where it is and how it is made.
pub(super) fn told_of(m: &Model, schema: &Schema) -> Vec<(EntityId, String)> {
    if !any(m, schema) {
        return Vec::new();
    }
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let ids = [PLATE_CLASS, BOLT_CLASS].iter().flat_map(|c| ids_of(m, schema, c)).collect::<Vec<_>>();
    ids.into_iter().filter_map(|id| {
        let make = prop_text(m, schema, id, EMBED_SET, "Make")?;
        let host = find_guid(m, &prop_text(m, schema, id, super::ifc_mount::PLACE_SET, "Host")?).ok()?;
        let f = frame_at(m, &units, id)?;
        Some((host, format!("{make} {}", f.o.iter().chain(&f.u).map(|x| format!("{:.4}", x + 0.0)).collect::<Vec<_>>().join(" "))))
    }).collect()
}

// ------------------------------------------------------------------------------------------- the face

/// An open face of concrete.
struct Face {
    f: Frame,
    /// Where nothing stands before it, and where there is concrete behind it; outlines with their holes, metres.
    open: Vec<Vec<[f64; 2]>>,
    solid: Vec<Vec<[f64; 2]>>,
    /// The box of the face of this body alone.
    own: [f64; 4],
}

/// Whether a box lies wholly in outlines with their holes.
fn on(loops: &[Vec<[f64; 2]>], b: [f64; 4]) -> bool {
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let mut odd = false;
    const LESS: f64 = 2e-5;
    let (lo, hi) = ([b[0] + LESS, b[1] + LESS], [b[2] - LESS, b[3] - LESS]);
    for l in loops {
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            if (p[1] > c[1]) != (q[1] > c[1]) && c[0] < p[0] + (c[1] - p[1]) * (q[0] - p[0]) / (q[1] - p[1]) {
                odd = !odd;
            }
            // what of the edge is in the box
            let (mut t0, mut t1) = (0.0f64, 1.0f64);
            for k in 0..2 {
                let v = q[k] - p[k];
                if v.abs() < 1e-12 {
                    if p[k] <= lo[k] || p[k] >= hi[k] {
                        t1 = -1.0;
                    }
                } else {
                    let (a, b) = ((lo[k] - p[k]) / v, (hi[k] - p[k]) / v);
                    t0 = t0.max(a.min(b));
                    t1 = t1.min(a.max(b));
                }
            }
            if t0 < t1 {
                return false;
            }
        }
    }
    odd
}

fn box_of(loops: &[Vec<[f64; 2]>]) -> [f64; 4] {
    loops.iter().flatten().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The face of a body that is nearest to a point. `look`: the way that it looks out, when that is known.
fn face_at(casts: &[(&Cast, &'static str)], near: &[Vec<usize>], i: usize, at: P, look: Option<P>) -> Option<Face> {
    let c = casts[i].0;
    let far = |t: &Tri| { let p = [at, at]; super::ifc_bar_lie::to_triangle(p, t) };
    let mut best: Option<(f64, Face)> = None;
    for (f, flat) in faces(&c.solid.tris) {
        if look.is_some_and(|w| dot(w, f.n) < 0.9) {
            continue;
        }
        // how far this face is, by its triangles
        let away = c.solid.tris.iter().filter(|t| t.iter().all(|p| dot(sub(*p, f.o), f.n).abs() < 2e-4)).map(far).fold(f64::INFINITY, f64::min);
        if best.as_ref().is_some_and(|b| away > b.0 - 1e-6) {
            continue;
        }
        let around = |by: f64| -> Vec<Vec<IP>> { near[i].iter().flat_map(|j| cut(&casts[*j].0.solid.tris, &f, by)).collect() };
        let (over, under) = (around(2e-5), around(-2e-5));
        let metres = |s: Vec<Vec<Vec<IP>>>| -> Vec<Vec<[f64; 2]>> { s.into_iter().flatten().map(|l| l.into_iter().map(|p| [p.x as f64 / FINE, p.y as f64 / FINE]).collect()).collect() };
        let open = metres(flat.overlay(&over, OverlayRule::Difference, FillRule::NonZero));
        if open.is_empty() {
            continue;
        }
        let more: Vec<Vec<IP>> = over.into_iter().chain(under).collect();
        let solid = metres(flat.overlay(&more, OverlayRule::Union, FillRule::NonZero));
        let own = box_of(&metres(vec![flat]));
        best = Some((away, Face { f, open, solid, own }));
    }
    let mut face = best?.1;
    // the ways along it are those of the body: along its edges, and up where it stands
    if face.f.n[2].abs() > 0.9 {
        if let Some(g) = frame_of(&c.solid.tris, UP) {
            let turned = Frame { o: face.f.o, u: g.u, v: cross(face.f.n, g.u), n: face.f.n };
            let again = |l: &mut Vec<Vec<[f64; 2]>>| l.iter_mut().flatten().for_each(|p| { let q = turned.to(face.f.from([p[0], p[1], 0.0])); *p = [q[0], q[1]]; });
            again(&mut face.open);
            again(&mut face.solid);
            let corners = |b: [f64; 4]| vec![vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]];
            let mut own = corners(face.own);
            again(&mut own);
            face.own = box_of(&own);
            face.f = turned;
        }
    }
    Some(face)
}

/// How much concrete there is behind a point of a face, straight in: through all that is poured together.
fn behind<'a>(casts: impl Iterator<Item = &'a Cast> + Clone, p: P, way: P, most: f64) -> f64 {
    let mut at = 0.001;
    let mut end = 0.0;
    // out of one body into the next
    for _ in 0..12 {
        let q = add(p, mul(way, at));
        let Some(c) = casts.clone().find(|c| inside(q, &c.solid)) else { break };
        let mut out = f64::INFINITY;
        for t in &c.solid.tris {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let k = dot(way, n);
            if k.abs() < 1e-12 {
                continue;
            }
            let s = dot(sub(t[0], q), n) / k;
            let x = add(q, mul(way, s));
            if s > 1e-7 && s < out && (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(x, t[i])), n) >= -1e-12) {
                out = s;
            }
        }
        if !out.is_finite() {
            break;
        }
        end = at + out;
        at = end + 0.0005;
        if at > most {
            return most;
        }
    }
    end
}

// ------------------------------------------------------------------------------------------- what is asked for

/// A number in metres, or millimetres' worth of a list of them.
fn list(p: &J, key: &'static str, n: usize) -> Result<Option<Vec<f64>>, ApiErr> {
    match p.get(key) {
        None | Some(J::Null) => Ok(None),
        Some(v) => {
            let a: Option<Vec<f64>> = v.as_array().filter(|a| a.len() == n).and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite() && *x > 0.0)).collect());
            a.map(Some).ok_or_else(|| Refusal::bad("param_bad_value", format!("\"{key}\" is a list of {n} numbers over nothing")).param(key).into())
        }
    }
}

fn out_of(key: &'static str, msg: String) -> Refusal {
    Refusal::bad("param_out_of_range", msg).param(key)
}

/// The least depth of an anchor with a plate at its end that a guide allows, metres (guide of 2019, 10.6 and 10.11).
fn least_deep(d: f64) -> f64 {
    let d = d * 1000.0;
    let deep = if d <= 10.0 { 60.0 } else if d <= 12.0 { 70.0 } else if d <= 16.0 { 80.0 } else if d <= 20.0 { 90.0 } else { 4.0 * d };
    f64::max(deep, 10.0 * d) / 1000.0
}

/// From the axis of an anchor to the edge of the concrete, and from one bolt to the next, in diameters.
fn edge_of(make: &Make) -> f64 {
    match (make.bolt(), make.end) { (false, _) => 3.5, (true, End::Plate(..)) => 6.0, (true, _) => 4.0 }
}

/// What a request says of how the part is made; how long it is comes later.
fn asked(p: &J) -> Result<(Make, bool), ApiErr> {
    let word = |k: &str, or: &str| p.get(k).and_then(J::as_str).map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= 40 && !s.contains([';', ',', '='])).unwrap_or(or).to_string();
    let bolt = p.get("bolt").and_then(J::as_str);
    let d = num(p, "d")?.unwrap_or(if bolt.is_some() { 0.02 } else { 0.01 });
    let sizes = if bolt.is_some() { BOLTS } else { ANCHORS };
    if !sizes.iter().any(|x| (x / 1000.0 - d).abs() < 1e-6) {
        let list = sizes.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(", ");
        return Err(out_of("d", format!("\"d\" is a diameter that there is: {list} mm")).details(json!({"list": list})).into());
    }
    let count = |key: &'static str, or: [usize; 2]| -> Result<[usize; 2], ApiErr> {
        let Some(a) = list(p, key, 2)? else { return Ok(or) };
        if a.iter().any(|x| x.fract() != 0.0 || *x > 10.0) || a[0] * a[1] > 40.0 {
            return Err(Refusal::bad("param_bad_value", format!("\"{key}\" is how many along and how many up, up to 10 each")).param(key).into());
        }
        Ok([a[0] as usize, a[1] as usize])
    };
    let length = num(p, "length")?;
    if let Some(l) = length.filter(|l| !(0.03..=3.0).contains(l)) {
        return Err(out_of("length", format!("\"length\" must be from 0.03 to 3, not {l}")).into());
    }
    if let Some(kind) = bolt {
        let end = match kind {
            "bent" => End::Bend((4.4 * d * 1000.0).round() / 1000.0),
            "plate" => match PLATES.iter().find(|x| (x.0 / 1000.0 - d).abs() < 1e-6) {
                Some(x) => End::Plate(x.1 / 1000.0, x.2 / 1000.0),
                None => return Err(out_of("d", "a bolt with a plate is M16 and thicker".into()).into()),
            },
            _ => return Err(Refusal::bad("param_bad_value", "\"bolt\" is bent or plate").param("bolt").into()),
        };
        let out = num(p, "out")?.unwrap_or(0.1);
        if !(0.02..=1.0).contains(&out) {
            return Err(out_of("out", format!("\"out\" must be from 0.02 to 1, not {out}")).into());
        }
        let count = count("count", [1, 1])?;
        let gap = match list(p, "spacing", 2)? { Some(g) => [g[0], g[1]], None => [0.2, 0.2] };
        let least = d * if kind == "bent" { 6.0 } else { 8.0 };
        if let Some(k) = (0..2).find(|k| count[*k] > 1 && gap[*k] < least - 1e-9) {
            return Err(Refusal::bad("anchors_close", format!("{} mm from bolt to bolt, not less than {}", mm(gap[k]), mm(least))).param("spacing").details(json!({"has": mm(gap[k]), "needs": mm(least)})).into());
        }
        return Ok((Make { plate: None, count, gap, d, long: length.unwrap_or(0.0), end, out, steel: [String::new(), word("steel", "ВСт3пс2")] }, length.is_none()));
    }
    let plate = list(p, "plate", 3)?.map_or([0.15, 0.15, 0.008], |a| [a[0], a[1], a[2]]);
    if plate[..2].iter().any(|x| !(0.04..=2.0).contains(x)) || !(0.003..=0.06).contains(&plate[2]) {
        return Err(out_of("plate", "a plate is from 40 mm to 2 m wide and from 3 to 60 mm thick".into()).into());
    }
    let thick = (WELD * d * 1000.0).ceil().max(6.0) / 1000.0;
    if plate[2] < thick - 1e-9 {
        return Err(Refusal::bad("plate_thin", format!("anchors of {} mm are welded to a plate of {} mm and more, this one has {}", mm(d), mm(thick), mm(plate[2]))).param("plate").details(json!({"d": mm(d), "has": mm(plate[2]), "needs": mm(thick)})).into());
    }
    let count = count("anchors", [2, 2])?;
    // from the edge of the plate to the first anchor
    let inset = ((2.5 * d * 200.0).ceil() / 200.0).max(0.025);
    let mut gap = [0.0; 2];
    for k in 0..2 {
        if count[k] > 1 {
            gap[k] = ((plate[k] - 2.0 * inset) / (count[k] - 1) as f64 * 1000.0 + 1e-6).floor() / 1000.0;
        }
    }
    if let Some(g) = list(p, "spacing", 2)? {
        for k in 0..2 {
            if count[k] > 1 {
                gap[k] = g[k];
                if gap[k] * (count[k] - 1) as f64 + 2.0 * d > plate[k] {
                    return Err(out_of("spacing", "the anchors do not go on the plate".into()).into());
                }
            }
        }
    }
    let least = 5.0 * d;
    if let Some(k) = (0..2).find(|k| count[*k] > 1 && gap[*k] < least - 1e-9) {
        return Err(Refusal::bad("anchors_close", format!("{} mm from anchor to anchor, not less than {}", mm(gap[k].max(0.0)), mm(least))).param("plate").details(json!({"has": mm(gap[k].max(0.0)), "needs": mm(least)})).into());
    }
    let end = match p.get("end").and_then(J::as_str) {
        None | Some("auto" | "plate") => End::Plate((4.0 * d * 200.0).ceil() / 200.0, (thick * 500.0).ceil() / 500.0),
        Some("plain") => End::Plain,
        Some(x) => return Err(Refusal::bad("param_bad_value", format!("\"end\" is auto, plain or plate, not {x}")).param("end").into()),
    };
    Ok((Make { plate: Some(plate), count, gap, d, long: length.unwrap_or(0.0), end, out: 0.0, steel: [word("plate_steel", "C245"), word("steel", "A400")] }, length.is_none()))
}

/// Whether a request says how a part is made.
#[cfg(test)]
pub(super) fn understood(p: &J) -> bool {
    asked(p).is_ok()
}

/// How long the anchors of a part are that has `room` of concrete behind its face: as long as their ribs need, or shorter with
/// a plate at the end. `full`: the length in which a bar gives all of its strength.
fn long_enough(make: &mut Make, auto: bool, choose: bool, room: f64, full: f64) -> Result<(), Box<Refusal>> {
    let down = |x: f64| (x * 100.0 + 1e-6).floor() / 100.0;
    let up = |x: f64| (x * 100.0 - 1e-6).ceil() / 100.0;
    let thin = |needs: f64| Box::new(Refusal::bad("concrete_thin", format!("there are {} mm of concrete behind the face, and this part needs {}", mm(room), mm(needs))).param("d").details(json!({"has": mm(room), "needs": mm(needs)})));
    if make.bolt() {
        let deep = make.d * if matches!(make.end, End::Plate(..)) { 15.0 } else { 25.0 };
        if auto {
            let plate = if let End::Plate(_, t) = make.end { t } else { 0.0 };
            // the whole length is one that bolts are made in
            let whole = LENGTHS.iter().map(|l| l / 1000.0).find(|l| *l >= make.out + deep + plate - 1e-9).unwrap_or(make.out + deep + plate);
            make.long = whole - make.out - plate;
        }
        return if make.deep() + COVER > room + 1e-9 { Err(thin(make.deep() + COVER)) } else { Ok(()) };
    }
    if auto {
        let t = make.plate.map_or(0.0, |p| p[2]);
        let plain = up(full);
        if t + plain + COVER <= room + 1e-9 && (choose || make.end == End::Plain) {
            (make.long, make.end) = (plain, End::Plain);
        } else {
            let End::Plate(_, e) = make.end else { return Err(thin(t + plain + COVER)) };
            make.long = down(room - COVER - t - e).min(up(15.0 * make.d).max(least_deep(make.d)));
            if make.long < least_deep(make.d) - 1e-9 {
                return Err(thin(t + least_deep(make.d) + e + COVER));
            }
        }
    }
    if !auto {
        // the ribs alone hold an anchor that is as long as they need
        if choose && make.long >= full - 1e-9 {
            make.end = End::Plain;
        }
        let least = if make.end == End::Plain { full } else { least_deep(make.d) };
        if make.long < least - 1e-9 {
            return Err(Box::new(Refusal::bad("anchor_short", format!("anchors of {} mm are {} mm long and more here, not {}", mm(make.d), mm(least).ceil(), mm(make.long))).param("length").details(json!({"d": mm(make.d), "has": mm(make.long), "needs": mm(least).ceil()}))));
        }
    }
    if make.deep() + COVER > room + 1e-9 { Err(thin(make.deep() + COVER)) } else { Ok(()) }
}

/// Where a part goes on a face: its middle, and by how many bars its anchors still go.
struct Seat {
    at: [f64; 2],
    clear: bool,
}

/// The nearest place to `ask` where the plate is on the face, the anchors are far enough from the edge of the concrete, and
/// nothing is in the way. `turn`: the ways of the part along the face. `lie`: what lies in the concrete, all of it and what of it
/// stays where it is; `others`: the plates of the other parts on this face, as boxes.
fn seat(face: &Face, make: &Make, turn: [[f64; 2]; 2], ask: [f64; 2], lie: [&Yard; 2], others: &[[f64; 4]], exact: bool) -> Option<Seat> {
    let [u, v] = turn;
    let on_face = |p: [f64; 2]| [u[0] * p[0] + v[0] * p[1], u[1] * p[0] + v[1] * p[1]];
    let around = |half: [f64; 2]| { let c = [on_face(half), on_face([half[0], -half[1]])]; [0, 1].map(|k| c[0][k].abs().max(c[1][k].abs())) };
    let far = [0, 1].map(|k| make.gap[k] * (make.count[k] - 1) as f64 / 2.0);
    let own = around(make.plate.map_or(far.map(|x| x + make.d), |p| [p[0] / 2.0, p[1] / 2.0]));
    let need = edge_of(make) * make.d;
    let mut round = around(far);
    round = round.map(|x| x + need);
    let b = face.own;
    let snap = |x: f64, from: f64| from + ((x - from) / GRID).round() * GRID;
    let from = if exact { ask } else { [snap(ask[0], b[0]), snap(ask[1], b[1])] };
    let fits = |c: [f64; 2]| {
        let mine = [c[0] - own[0], c[1] - own[1], c[0] + own[0], c[1] + own[1]];
        on(&face.open, mine) && on(&face.solid, [c[0] - round[0], c[1] - round[1], c[0] + round[0], c[1] + round[1]]) && !others.iter().any(|o| mine[0] < o[2] && o[0] < mine[2] && mine[1] < o[3] && o[1] < mine[3])
    };
    let lines = stretches(make);
    // `less`: so much thinner, for what is left to the hand
    let passes = |c: [f64; 2], lie: &Yard, less: f64| lines.iter().all(|(l, d)| {
        // what stands out of the concrete is in nobody's way
        let l: Vec<P> = l.iter().map(|p| { let q = on_face([p[0], p[1]]); face.f.from([c[0] + q[0], c[1] + q[1], p[2].min(0.0)]) }).collect();
        lie.free(&l, *d - less)
    });
    let clear = |c: [f64; 2], lie: &Yard| passes(c, lie, 0.0);
    if exact {
        return fits(from).then(|| Seat { at: from, clear: passes(from, lie[1], HAND) });
    }
    let n = (AWAY / GRID) as i32;
    let mut places: Vec<(i32, i32, i32)> = (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i * i + j * j, i, j))).filter(|x| x.0 <= n * n).collect();
    places.sort_unstable();
    let at = |x: &(i32, i32, i32)| [from[0] + x.1 as f64 * GRID, from[1] + x.2 as f64 * GRID];
    let first = places.iter().position(|x| fits(at(x)))?;
    let least = (places[first].0 as f64).sqrt() * GRID;
    let within = |by: f64, lie: &Yard| places[first..].iter().take_while(|x| (x.0 as f64).sqrt() * GRID <= least + by + 1e-9).find(|x| fits(at(x)) && clear(at(x), lie));
    let free = within(LITTLE, lie[0]).or_else(|| within(ASIDE, lie[1]));
    Some(free.map_or_else(|| Seat { at: at(&places[first]), clear: passes(at(&places[first]), lie[1], HAND) }, |x| Seat { at: at(x), clear: true }))
}

// ------------------------------------------------------------------------------------------- set

/// `add_embed`: see the head of the file.
pub(super) fn add_embed(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let point = |key: &str| p.get(key).and_then(J::as_array).filter(|a| a.len() == 3).and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>()).map(|a| [a[0], a[1], a[2]]);
    let at = point("at").ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "add_embed needs \"at\": [x, y, z] in metres, a place on the concrete").param("at")))?;
    let look = point("face").and_then(unit);
    let exact = p.get("exact").and_then(J::as_bool).unwrap_or(false);
    let turn = num(p, "turn")?.unwrap_or(0.0);
    let (mut make, auto) = asked(p)?;
    let choose = p.get("end").and_then(J::as_str).is_none_or(|e| e == "auto");
    // ---- where it goes
    let (f, seat, moved, room, storey, side, laid) = {
        let r = Reader::new(m, schema, false)?;
        let kind = r.kind(target).unwrap_or("other");
        let casts = super::ifc_joint::concrete(&r);
        let all: Vec<(&Cast, &'static str)> = super::ifc_drawings::concrete_among(&r, &casts, &super::ifc_joint::hosts(&r));
        let Some(i) = all.iter().position(|c| c.0.id == target) else {
            return Err(Refusal::new("not_supported_for_format", "embed_not_here", format!("an embedded part goes into concrete that is cast on the site, and this is: {kind}")).param(kind).into());
        };
        let near = neighbours(&all, 0.01);
        let face = face_at(&all, &near, i, at, look).ok_or_else(|| ApiErr::from(Refusal::bad("embed_no_face", "the element has no open face there").param("at")))?;
        let q = face.f.to(at);
        // ---- how long the anchors are: by the least concrete behind them, on the way that they go
        let full = {
            let norm = Norm::asked(&json!({"norm": "sp63"}))?.ok_or_else(|| super::err("internal", "the numbers of the code cannot be read"))?;
            let rbt = r.material(target).and_then(|c| norm.rbt(&c)).unwrap_or(1.05);
            let rs = norm.rs(&make.steel[1]).unwrap_or(350.0);
            norm.anchor(make.d * 1000.0, rs, rbt).max(200.0) / 1000.0
        };
        let (s, c) = (crate::exact::sin(turn.to_radians()), crate::exact::cos(turn.to_radians()));
        let ways = [[c, s], [-s, c]];
        // ---- what lies in the concrete already; bars that were laid by a rule will go round it
        let laid = super::ifc_lay_rebar::has_rule(m, schema, target);
        let round = all[i].0.solid.cube.grown(0.3);
        let (mut whole, mut stays) = (Yard::default(), Yard::default());
        // the bars of a net and stirrups go aside, those along a beam or a column do not
        let net = ["slab", "roof", "wall", "raft"].contains(&all[i].1);
        for (host, l, d) in super::ifc_lay_rebar::lines(&r) {
            if !Cube::of(l.iter().copied()).meets(&round) {
                continue;
            }
            whole.put(&l, d);
            let long: f64 = l.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
            let tie = l.len() > 4 && len(sub(l[0], l[l.len() - 1])) < 0.5 * long;
            if !(host == Some(target) && laid && (net || tie)) {
                stays.put(&l, d);
            }
        }
        for x in in_the_way(m, schema).iter().filter(|x| Cube::of(x.0.iter().copied()).meets(&round)) {
            whole.put(&x.0, x.1);
            stays.put(&x.0, x.1);
        }
        let yard = [&whole, &stays];
        let units = ifc::geometry::units::resolve(m).map_err(|e| super::err("model_broken", format!("project units: {e}")))?;
        let others: Vec<[f64; 4]> = ids_of(m, schema, PLATE_CLASS).into_iter().filter_map(|id| {
            let make = Make::read(&prop_text(m, schema, id, EMBED_SET, "Make")?)?;
            let (g, [a, b, _]) = (frame_at(m, &units, id)?, make.plate?);
            let c = [[-a, -b], [a, -b], [a, b], [-a, b]].map(|x| face.f.to(g.from([x[0] / 2.0, x[1] / 2.0, 0.0])));
            (c[0][2].abs() < 0.02).then(|| box_of(&[c.iter().map(|x| [x[0], x[1]]).collect()]))
        }).collect();
        // the length follows from the place and the place from the length: twice is enough on a face that is even
        let mut found: Option<(Seat, f64)> = None;
        let mut ask = [q[0], q[1]];
        for _ in 0..3 {
            let room = |c: [f64; 2]| make.places().iter().map(|x| { let y = [ways[0][0] * x[0] + ways[1][0] * x[1], ways[0][1] * x[0] + ways[1][1] * x[1]]; behind(all.iter().map(|c| c.0), face.f.from([c[0] + y[0], c[1] + y[1], 0.0]), mul(face.f.n, -1.0), 3.5) }).fold(f64::INFINITY, f64::min);
            let deep = room(found.as_ref().map_or(ask, |x| x.0.at));
            let mut one = make.clone();
            let short = long_enough(&mut one, auto, choose, deep, full);
            if found.is_none() && short.is_err() {
                // asked for beside the face: first a place on it
                one.long = one.long.max(0.05);
            } else if let Err(e) = short {
                // thinner anchors go less deep: the thickest that this concrete has room for
                let less = ANCHORS.iter().rev().map(|d| d / 1000.0).filter(|d| !make.bolt() && *d < make.d - 1e-9).find(|d| {
                    let mut q = p.clone();
                    q["d"] = json!(d);
                    q.as_object_mut().map(|o| o.remove("length"));
                    asked(&q).is_ok_and(|(mut x, _)| long_enough(&mut x, true, true, deep, f64::INFINITY).is_ok())
                });
                let Some(d) = less else { return Err((*e).into()) };
                let mut q = p.clone();
                q["d"] = json!(d);
                q.as_object_mut().map(|o| o.remove("length"));
                return Err(e.fix(json!({"op": "edit", "action": "add_embed", "target": guid(m, schema, target), "params": q})).into());
            }
            let Some(s) = seat(&face, &one, ways, ask, yard, &others, exact) else {
                let free = if exact { seat(&face, &one, ways, ask, yard, &others, false) } else { None };
                let b = box_of(&face.open);
                let mut x = Refusal::bad("embed_no_room", format!("the part does not go on this face there: the face is {} by {} mm, an anchor stands {} mm and more from the edge of the concrete", mm(b[2] - b[0]), mm(b[3] - b[1]), mm(edge_of(&make) * make.d)))
                    .param("at").details(json!({"wide": mm(b[2] - b[0]).round(), "high": mm(b[3] - b[1]).round(), "edge": mm(edge_of(&make) * make.d)}));
                if let Some(s) = free {
                    let mut q = p.clone();
                    q["at"] = json!(face.f.from([s.at[0], s.at[1], 0.0]).map(r3));
                    x = x.fix(json!({"op": "edit", "action": "add_embed", "target": guid(m, schema, target), "params": q}));
                }
                return Err(x.into());
            };
            let done = found.as_ref().is_some_and(|x| (x.0.at[0] - s.at[0]).abs() + (x.0.at[1] - s.at[1]).abs() < 1e-9) && one == make;
            let had = if found.is_none() { f64::NAN } else { deep };
            ask = if exact { s.at } else { ask };
            found = Some((s, had));
            if done {
                break;
            }
            make = one;
            if !auto && had.is_finite() {
                break;
            }
        }
        let (s, room) = found.ok_or_else(|| super::err("internal", "no place was looked for"))?;
        let w = |a: [f64; 2]| add(mul(face.f.u, a[0]), mul(face.f.v, a[1]));
        let f = Frame { o: face.f.from([s.at[0], s.at[1], 0.0]), u: w(ways[0]), v: w(ways[1]), n: face.f.n };
        let moved = len(sub(f.o, face.f.from([q[0], q[1], 0.0])));
        let b = face.own;
        let side = [s.at[0] - b[0], b[2] - s.at[0], s.at[1] - b[1], b[3] - s.at[1]];
        (f, s, moved, room, r.storey(target).and_then(|s| guid(m, schema, s)), side, laid)
    };
    // ---- how it is written: a plate with all its anchors is one element, every bolt one of its own
    let each: Vec<([f64; 2], Make)> = if make.bolt() { make.places().into_iter().map(|c| (c, Make { count: [1, 1], gap: [0.0; 2], ..make.clone() })).collect() } else { vec![([0.0; 2], make.clone())] };
    let name = p.get("name").and_then(J::as_str).map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= 100).map_or_else(|| make.called(), str::to_string);
    let (class, kind) = if make.bolt() { (BOLT_CLASS, "ANCHORBOLT") } else { (PLATE_CLASS, "ANCHORPLATE") };
    let old = schema.name().to_ascii_uppercase().starts_with("IFC2X3");
    let mut guids = Vec::new();
    for (c, one) in &each {
        let tname = format!("{} L={} {}", one.called(), mm(one.long), match one.end { End::Plain => "plain", End::Plate(..) => "plate", End::Bend(_) => "bent" });
        let ty = super::ifc_mep::type_of(m, schema, class, &tname, (!old).then_some(kind), old.then_some(kind), one.parts(), t)?;
        let o = f.from([c[0], c[1], 0.0]);
        let id = super::ifc_mep::stand(m, schema, storey.as_deref(), (class, &name, (!old).then_some(kind), old.then_some(kind)), ty, (o, f.u, f.n))?;
        let text = |k: &str, v: String| (id, EMBED_SET.to_string(), k.to_string(), json!(v), Some("IFCTEXT"));
        let mut props = vec![text("Make", one.told()), (id, EMBED_SET.to_string(), "Mass".to_string(), json!((one.mass() * 1000.0).round() / 1000.0), Some("IFCREAL"))];
        if one.bolt() {
            props.push(text("Standard", format!("{} {BOLT_STANDARD}", standard_of(one))));
        }
        write_props(m, schema, props, t)?;
        if one.bolt() {
            // the sizes of a bolt have attributes of their own
            let to = ifc::geometry::units::resolve(m).map_or(1.0, |u| u.length_to_metres);
            for (k, v) in [("NominalDiameter", one.d), ("NominalLength", one.out + one.long)] {
                super::ifc_edit::set_attr(m, schema, id, &json!({"name": k, "value": v / to}), &mut Touched::default())?;
            }
        }
        super::ifc_mount::tie(m, schema, id, target, "face", t)?;
        let g = guid(m, schema, id).unwrap_or_default();
        t.created.push(g.clone());
        guids.push(g);
    }
    let mut told = json!({
        "guids": guids, "name": name, "at": f.o.map(r3), "looks": f.n.map(r3), "left": r3(side[0]), "right": r3(side[1]), "down": r3(side[2]), "up": r3(side[3]),
        "length": r3(make.long), "end": match make.end { End::Plain => "plain", End::Plate(..) => "plate", End::Bend(_) => "bent" }, "deep": r3(make.deep()), "concrete": r3(room), "mass": r3(make.mass()), "clear": seat.clear, "bars_go_round": laid,
    });
    if moved > 0.0005 {
        told["moved"] = json!(r3(moved));
    }
    t.info.insert("guid".into(), json!(guids.first()));
    t.info.insert("class".into(), json!(class));
    t.info.insert("embed".into(), told);
    Ok(())
}

/// A bolt as the standard has it: `1.1.M20x500`.
pub(crate) fn standard_of(make: &Make) -> String {
    let kind = if matches!(make.end, End::Plate(..)) { "2.1" } else { "1.1" };
    let plate = if let End::Plate(_, t) = make.end { t } else { 0.0 };
    format!("{kind}.М{:.0}×{:.0} {}", make.d * 1000.0, (make.out + make.long + plate) * 1000.0, make.steel[1])
}

/// After an edit: a part stays flush with the face that it is in when the concrete gets thicker or thinner, and when it is
/// pushed along or off the face itself.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    if !any(m, schema) {
        return Ok(());
    }
    let touched: Vec<EntityId> = t.created.iter().chain(&t.changed).filter_map(|g| find_guid(m, g).ok()).collect();
    let mine: Vec<(EntityId, EntityId)> = [PLATE_CLASS, BOLT_CLASS].iter().flat_map(|c| ids_of(m, schema, c)).filter_map(|id| {
        prop_text(m, schema, id, EMBED_SET, "Make")?;
        let host = find_guid(m, &prop_text(m, schema, id, super::ifc_mount::PLACE_SET, "Host")?).ok()?;
        (touched.contains(&host) || touched.contains(&id)).then_some((id, host))
    }).collect();
    if mine.is_empty() {
        return Ok(());
    }
    let hosts: Vec<EntityId> = mine.iter().map(|x| x.1).collect();
    let off: Vec<(EntityId, P)> = {
        let r = Reader::new(m, schema, false)?;
        let units = ifc::geometry::units::resolve(m).map_err(|e| super::err("model_broken", format!("project units: {e}")))?;
        let casts: Vec<Cast> = bodies(m, &hosts, true).into_iter().filter(|b| !b.tris.is_empty()).filter_map(|b| Some(Cast::new(&r, b.id, r.kind(b.id).and_then(|k| CAST.iter().find(|c| **c == k)).copied()?, b.tris))).collect();
        mine.iter().filter_map(|(id, host)| {
            let c = casts.iter().find(|c| c.id == *host)?;
            let f = frame_at(m, &units, *id)?;
            let by = off_face(c, &f)?;
            (by.abs() > 0.0005).then_some((*id, mul(f.n, by)))
        }).collect()
    };
    for (id, by) in off {
        let whole = Transform { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: by };
        place_delta(m, schema, id, whole, t)?;
        if let Some(g) = guid(m, schema, id).filter(|g| !t.changed.contains(g) && !t.created.contains(g)) {
            t.changed.push(g);
        }
    }
    Ok(())
}

/// The parts of ours that are cast into an element.
pub(super) fn cast_into(m: &Model, schema: &Schema, host: EntityId) -> Vec<EntityId> {
    if !any(m, schema) {
        return Vec::new();
    }
    let mut out: Vec<EntityId> = super::ifc_mount::hosted(m, schema, host).into_iter().filter(|e| prop_text(m, schema, *e, EMBED_SET, "Make").is_some()).collect();
    out.sort_unstable();
    out
}

/// A copy of an element has parts of its own: those of `from` once more, `by` away, in `to`.
pub(super) fn copy_with(m: &mut Model, schema: &'static Schema, from: EntityId, to: EntityId, by: P) -> Result<Vec<EntityId>, ApiErr> {
    let mut out = Vec::new();
    for e in cast_into(m, schema, from) {
        let Some(copy) = super::ifc_author::copy_whole(m, schema, e)?.first().map(|x| x.1) else { continue };
        let mut scratch = Touched::default();
        if len(by) > 1e-9 {
            place_delta(m, schema, copy, Transform { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: by }, &mut scratch)?;
        }
        super::ifc_mount::tie(m, schema, copy, to, "face", &mut scratch)?;
        out.push(copy);
    }
    Ok(out)
}

/// How far the nearest face of a body that looks the same way is before the middle of a part.
pub(super) fn off_face(c: &Cast, f: &Frame) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in &c.solid.tris {
        let Some(n) = unit(cross(sub(t[1], t[0]), sub(t[2], t[0]))) else { continue };
        if dot(n, f.n).abs() < 0.9999 {
            continue;
        }
        let h = dot(sub(t[0], f.o), f.n);
        let x = add(f.o, mul(f.n, h));
        // the face looks out: a little before it there is no concrete
        if (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(x, t[i])), n) >= -1e-7) && best.is_none_or(|b| h.abs() < b.abs()) && !inside(add(x, mul(f.n, 0.0007)), &c.solid) {
            best = Some(h);
        }
    }
    best
}

/// What of the concrete round an embedded part is not as it has to be.
pub(super) enum Amiss {
    /// So far before or behind the face, millimetres.
    Off(f64),
    /// So much concrete over the end of an anchor, and so much is needed.
    Deep(f64, f64),
    /// From the axis of an anchor to the edge of the concrete, and so much is needed.
    Edge(f64, f64),
}

/// Looks at the concrete round a part of ours. `all`: the bodies, each with what it is, and `near` those beside each.
pub(super) fn amiss(e: &Embed, all: &[(&Cast, &'static str)], near: &[Vec<usize>]) -> Vec<Amiss> {
    let (Some(make), Some(i)) = (&e.make, e.host.and_then(|h| all.iter().position(|c| c.0.id == h))) else { return Vec::new() };
    let mut out = Vec::new();
    match off_face(all[i].0, &e.f) {
        Some(h) if mm(h).abs() < 1.0 => {}
        h => out.push(Amiss::Off(h.map_or(f64::INFINITY, mm))),
    }
    let places = make.places();
    let room = places.iter().map(|p| behind(all.iter().map(|c| c.0), e.f.from([p[0], p[1], 0.0]), mul(e.f.n, -1.0), 5.0)).fold(f64::INFINITY, f64::min);
    let over = mm(room - make.deep());
    if over < mm(COVER) - 1.0 {
        out.push(Amiss::Deep(over, mm(COVER)));
    }
    if let Some(face) = face_at(all, near, i, e.f.o, Some(e.f.n)) {
        let need = edge_of(make) * make.d;
        let far = |p: [f64; 2]| {
            let q = face.f.to(e.f.from([p[0], p[1], 0.0]));
            // the largest box round it that is all on concrete, by halves
            let fits = |r: f64| on(&face.solid, [q[0] - r, q[1] - r, q[0] + r, q[1] + r]);
            if fits(need) { return need; }
            let (mut lo, mut hi) = (0.0, need);
            for _ in 0..16 {
                let mid = (lo + hi) / 2.0;
                if fits(mid) { lo = mid } else { hi = mid }
            }
            lo
        };
        let least = places.iter().map(|p| far(*p)).fold(f64::INFINITY, f64::min);
        if mm(least) < mm(need) - 1.0 {
            out.push(Amiss::Edge(mm(least), mm(need)));
        }
    }
    out
}

/// Where a part would pass between the bars, as a shift along its face; nothing when there is no such place near by.
pub(super) fn way_out(e: &Embed, all: &[(&Cast, &'static str)], near: &[Vec<usize>], lie: &Yard) -> Option<P> {
    let (make, i) = (e.make.as_ref()?, e.host.and_then(|h| all.iter().position(|c| c.0.id == h))?);
    let face = face_at(all, near, i, e.f.o, Some(e.f.n))?;
    let ways = [e.f.u, e.f.v].map(|w| [dot(w, face.f.u), dot(w, face.f.v)]);
    let q = face.f.to(e.f.o);
    let s = seat(&face, make, ways, [q[0], q[1]], [lie, lie], &[], false).filter(|s| s.clear)?;
    Some(sub(face.f.from([s.at[0], s.at[1], 0.0]), face.f.from([q[0], q[1], 0.0])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate() -> Make {
        Make { plate: Some([0.15, 0.15, 0.008]), count: [2, 2], gap: [0.1, 0.1], d: 0.01, long: 0.15, end: End::Plate(0.04, 0.008), out: 0.0, steel: ["C245".into(), "A400".into()] }
    }

    #[test]
    fn a_part_says_how_it_is_made_and_is_read_again() {
        let mut bolt = plate();
        (bolt.plate, bolt.end, bolt.out, bolt.d, bolt.count) = (None, End::Bend(0.088), 0.1, 0.02, [1, 1]);
        for x in [plate(), bolt] {
            assert_eq!(Make::read(&x.told()), Some(x.clone()), "{}", x.told());
        }
        assert_eq!([Make::read(""), Make::read("plate=1x2; anchors=2x2")], [None, None]);
    }

    #[test]
    fn the_steel_of_a_part_is_that_of_the_tables() {
        // 150 × 150 × 8 is 1.413 kg, a metre of 10 mm 0.617, a plate 40 × 40 × 8 0.100
        assert_eq!(plate().masses().map(|x| (x * 1000.0).round() / 1000.0), [1.413, 0.092, 0.1]);
        // GOST 24379.1-2012, table B.1: a bent stud of 800 mm; within two per cent
        for (d, kg) in [(12.0, 0.74), (16.0, 1.33), (20.0, 2.11), (24.0, 3.09), (30.0, 4.88), (36.0, 7.15)] {
            let e = (4.4f64 * d).round() / 1000.0;
            let x = Make { plate: None, count: [1, 1], gap: [0.0; 2], d: d / 1000.0, long: 0.7, end: End::Bend(e), out: 0.1, steel: Default::default() };
            assert!((x.mass() / kg - 1.0).abs() < 0.02, "M{d}: {} against {kg}", x.mass());
        }
    }

    #[test]
    fn a_box_is_on_a_face_when_all_of_it_is() {
        let face = vec![vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]], vec![[1.0, 1.0], [1.0, 2.0], [2.0, 2.0], [2.0, 1.0]]];
        let b = |x: f64, y: f64, h: f64| on(&face, [x - h, y - h, x + h, y + h]);
        assert_eq!([b(0.5, 0.5, 0.4), b(0.1, 0.5, 0.2), b(1.5, 1.5, 0.2), b(0.9, 1.5, 0.2), b(3.0, 1.5, 0.9), b(1.5, 1.5, 0.9), b(5.0, 1.0, 0.1)], [true, false, false, false, true, false, false]);
        // flush with an edge is on it
        assert!(b(0.5, 0.5, 0.5));
    }

    #[test]
    fn how_long_anchors_are_follows_from_the_concrete() {
        let long = |room: f64| { let mut x = plate(); long_enough(&mut x, true, true, room, 0.334).ok().map(|_| (mm(x.long), x.end)) };
        assert_eq!(long(0.4), Some((340.0, End::Plain)));
        assert_eq!(long(0.3), Some((150.0, End::Plate(0.04, 0.008))));
        // 160 less the cover of 30 and two plates of 8
        assert_eq!(long(0.16), Some((110.0, End::Plate(0.04, 0.008))));
        assert_eq!(long(0.14), None);
    }
}
