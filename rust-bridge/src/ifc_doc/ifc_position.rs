// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Positions of reinforcement: bars of one diameter, steel and shape are one position with one number. A shape is read
//! from the axis of a bar as it is drawn: its straight parts, the bends between them and how each bend stands to the one
//! before it. Two bars have the same shape when all of that agrees to a millimetre and a degree, from whichever end one
//! reads them.
//!
//! The numbers that a model has (`SKT_Rebar.Position` on a bar, a type that is named by a number) stay; the other
//! positions get the next ones, by the concrete that they lie in, from the thick bars to the thin and from the long to
//! the short.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;

use ifc::EntityId;
use serde_json::{json, Value as J};

use crate::exact;

use super::ifc_bar::Bar;
use super::ifc_curve::Line;
use super::ifc_edit::{cross, dot, guid, is_a, unit, V3};
use super::ifc_mep::{attr_enum, name_of, prop_real};
use super::ifc_penetration::{bodies, prop_text};
use super::ifc_report::r3;
use super::ifc_shape::sub;
use super::ifc_takeoff::{Reader, KINDS};
use super::IfcDoc;

/// The property set in which this program writes what it knows of a bar.
pub(super) const STEEL_SET: &str = "SKT_Rebar";

/// The sides of the concrete that a bar can lie on, in the order of a legend.
const FACES: &[&str] = &["lower", "upper", "level", "upright", "ties"];

#[derive(Clone, Debug)]
pub(super) struct Bend {
    /// How far the bar turns, in radians.
    pub angle: f64,
    /// The radius of its axis; 0 for a corner that is drawn sharp.
    pub radius: f64,
    /// The angle from the plane of the bend before to this one: 0, it turns on the same way, half a turn, it turns back.
    pub twist: f64,
}

/// What a bar looks like once it is out of the concrete.
#[derive(Clone, Debug, Default)]
pub(super) struct Shape {
    /// The straight parts, one more than there are bends, in metres.
    pub legs: Vec<f64>,
    pub bends: Vec<Bend>,
    pub diameter: f64,
    /// Its ends meet in a corner: a stirrup that is drawn without hooks.
    pub closed: bool,
}

enum Piece {
    Leg(V3, f64),
    /// The angle, the radius, the axis that it turns about.
    Arc(f64, f64, V3),
}

fn pieces(l: &Line, d: f64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let leg = |out: &mut Vec<Piece>, a: V3, b: V3| {
        let w = sub(b, a);
        if let Some(u) = unit(w).filter(|_| dot(w, w) > 1e-10) {
            out.push(Piece::Leg(u, dot(w, w).sqrt()));
        }
    };
    let mut at = 0;
    for r in &l.arcs {
        l.points[at.min(r.first)..=r.first].windows(2).for_each(|w| leg(&mut out, w[0], w[1]));
        if let Some(n) = unit(cross(r.x, r.y)) {
            out.push(Piece::Arc(r.sweep.abs(), r.radius(), if r.sweep < 0.0 { n.map(|x| -x) } else { n }));
        }
        at = r.last;
    }
    l.points[at..].windows(2).for_each(|w| leg(&mut out, w[0], w[1]));
    chords(out, d)
}

/// A bend that is drawn as a row of short straight parts is a bend.
fn chords(list: Vec<Piece>, d: f64) -> Vec<Piece> {
    let turn = |a: &Piece, b: &Piece| match (a, b) {
        (Piece::Leg(u, _), Piece::Leg(v, _)) => unit(cross(*u, *v)).map(|n| (exact::acos(dot(*u, *v).clamp(-1.0, 1.0)), n)),
        _ => None,
    };
    let short = |p: &Piece| matches!(p, Piece::Leg(_, l) if *l < 4.0 * d);
    let small = |t: &(f64, V3)| t.0 > 0.01 && t.0 < 0.8;
    let mut out: Vec<Piece> = Vec::new();
    let mut i = 0;
    while i < list.len() {
        // a short part between two small turns to one side begins a bend; the parts that go on so belong to it
        let mut j = i;
        let mut bend = (0.0, [0.0; 3]);
        while i > 0 && j + 1 < list.len() && short(&list[j]) {
            let (Some(a), Some(b)) = (turn(&list[j - 1], &list[j]).filter(small), turn(&list[j], &list[j + 1]).filter(small)) else { break };
            if dot(a.1, b.1) < 0.9 || (j > i && dot(bend.1, b.1) < 0.9) {
                break;
            }
            if j == i {
                bend = a;
            }
            bend.0 += b.0;
            j += 1;
        }
        if j > i {
            let long: f64 = list[i..j].iter().map(|p| if let Piece::Leg(_, l) = p { *l } else { 0.0 }).sum();
            // the parts are the chords of the arc, with half a step at both ends
            let step = bend.0 / (j - i) as f64;
            out.push(Piece::Arc(bend.0, long / (j - i) as f64 / (2.0 * exact::sin(step / 2.0)), bend.1));
            i = j;
        } else {
            out.push(match &list[i] {
                Piece::Leg(u, l) => Piece::Leg(*u, *l),
                Piece::Arc(a, r, n) => Piece::Arc(*a, *r, *n),
            });
            i += 1;
        }
    }
    out
}

impl Shape {
    pub fn of(bar: &Bar) -> Shape {
        let d = 2.0 * bar.radius;
        let mut out = Shape { legs: vec![0.0], bends: Vec::new(), diameter: d, closed: false };
        let mut normals: Vec<V3> = Vec::new();
        // the way that the bar goes at the end of what is read
        let mut going: Option<V3> = None;
        let mut bend = |out: &mut Shape, angle: f64, radius: f64, n: V3, going: Option<V3>| {
            // one bend in two arcs
            if let (Some(last), Some(m)) = (out.bends.last_mut(), normals.last()) {
                if out.legs.last().is_some_and(|l| *l < 1e-4) && dot(*m, n) > 0.99 && (last.radius - radius).abs() < 0.05 * radius.max(1e-9) {
                    last.angle += angle;
                    return;
                }
            }
            let twist = match (normals.last(), going) {
                (Some(m), Some(along)) => exact::atan2(dot(cross(*m, n), along), dot(*m, n)),
                _ => 0.0,
            };
            normals.push(n);
            out.bends.push(Bend { angle, radius, twist: if twist < -PI + 0.01 { PI } else { twist } });
            out.legs.push(0.0);
        };
        for p in pieces(&bar.axis, d) {
            match p {
                Piece::Leg(u, l) => {
                    if let Some(g) = going {
                        let a = exact::acos(dot(g, u).clamp(-1.0, 1.0));
                        if let Some(n) = unit(cross(g, u)).filter(|_| a > 0.017) {
                            bend(&mut out, a, 0.0, n, going);
                        }
                    }
                    going = Some(u);
                    if let Some(last) = out.legs.last_mut() {
                        *last += l;
                    }
                }
                Piece::Arc(a, r, n) => {
                    bend(&mut out, a, r, n, going);
                    // turned about the axis of the bend by its angle
                    going = going.map(|g| { let (s, c) = exact::sin_cos(a); let side = cross(n, g); [0, 1, 2].map(|k| g[k] * c + side[k] * s) });
                }
            }
        }
        let ends = bar.axis.points.first().zip(bar.axis.points.last()).map(|(a, b)| sub(*b, *a));
        out.closed = out.bends.len() > 1 && ends.is_some_and(|w| dot(w, w).sqrt() < 1.5 * d);
        out
    }

    /// What a bend adds to a straight part beside it when that is measured over the outer faces.
    fn outer(&self, b: &Bend) -> f64 {
        let r = b.radius + self.diameter / 2.0;
        if b.angle <= PI / 2.0 + 1e-6 { r * exact::tan(b.angle / 2.0) } else { r }
    }

    fn sides(&self, less: f64) -> Vec<f64> {
        let n = self.bends.len();
        (0..=n)
            .map(|i| {
                // where a drawn stirrup closes there is a corner like the one before it
                let closing = if self.closed { self.bends.last() } else { None };
                let ends = [if i == 0 { closing } else { self.bends.get(i - 1) }, if i < n { self.bends.get(i) } else { closing }].into_iter().flatten();
                ends.fold(self.legs[i], |l, b| l + self.outer(b) - less * self.diameter * exact::tan(b.angle.min(PI / 2.0) / 2.0))
            })
            .collect()
    }

    /// The sides over the outer faces, as a bent bar is dimensioned.
    pub fn outside(&self) -> Vec<f64> {
        self.sides(0.0)
    }

    /// The sides between the inner faces, as a stirrup is dimensioned.
    pub fn inside(&self) -> Vec<f64> {
        self.sides(1.0)
    }

    /// The length to cut, along the axis; a corner that is drawn sharp is bent round the smallest mandrel, `inner` its radius.
    pub fn length(&self, inner: f64) -> f64 {
        let r = inner + self.diameter / 2.0;
        self.legs.iter().sum::<f64>() + self.bends.iter().map(|b| if b.radius > 1e-6 { b.radius * b.angle } else { -r * (2.0 * exact::tan(b.angle.min(3.0) / 2.0) - b.angle) }).sum::<f64>()
    }

    fn turns_on(&self) -> bool {
        self.bends.iter().skip(1).all(|b| b.twist.abs() < 0.2)
    }

    /// A word for the shape.
    pub fn form(&self) -> &'static str {
        let round = |deg: f64| deg.to_radians();
        let a: Vec<f64> = self.bends.iter().map(|b| b.angle).collect();
        let all: f64 = a.iter().sum();
        match a.len() {
            0 => "straight",
            _ if a.iter().any(|x| *x > round(300.0)) => "ring",
            1 if a[0] > round(125.0) => "hook",
            1 => "angle",
            _ if self.turns_on() && a.len() > 2 && all > round(250.0) => "stirrup",
            2 if self.turns_on() && a.iter().all(|x| *x > round(125.0)) => "hooks",
            2 if self.turns_on() => "u",
            2 if (self.bends[1].twist.abs() - PI).abs() < 0.2 => if a[0] < round(75.0) { "crank" } else { "z" },
            _ => "bent",
        }
    }

    /// What two bars of one shape have in common, the same from both ends.
    pub fn key(&self) -> Vec<i64> {
        let mm = |x: f64| (x * 1000.0).round() as i64;
        let deg = |x: f64| x.to_degrees().round() as i64;
        let sides: Vec<i64> = self.outside().into_iter().map(mm).collect();
        let radii: Vec<i64> = self.bends.iter().map(|b| mm(b.radius)).collect();
        let angles: Vec<i64> = self.bends.iter().map(|b| deg(b.angle)).collect();
        let twists: Vec<i64> = self.bends.iter().skip(1).map(|b| deg(b.twist) / 5).collect();
        let there: Vec<i64> = [&sides, &angles, &radii, &twists].into_iter().flatten().copied().collect();
        let back: Vec<i64> = [&sides, &angles, &radii, &twists].into_iter().flat_map(|v| v.iter().rev()).copied().collect();
        there.min(back)
    }

    /// The corners of the bar with sides so long, and the way across each of its bends.
    fn walked(&self, sides: &[f64]) -> (Vec<V3>, Vec<V3>) {
        let (mut at, mut d, mut n) = ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let (mut p, mut across) = (vec![at], Vec::new());
        for (i, l) in sides.iter().enumerate() {
            at = [0, 1, 2].map(|k| at[k] + d[k] * l);
            p.push(at);
            let Some(b) = self.bends.get(i) else { break };
            let turn = |v: V3, about: V3, by: f64| {
                let (s, c) = exact::sin_cos(by);
                let (w, along) = (cross(about, v), dot(about, v));
                [0, 1, 2].map(|k| v[k] * c + w[k] * s + about[k] * along * (1.0 - c))
            };
            if i > 0 {
                n = turn(n, d, b.twist);
            }
            across.push(n);
            d = turn(d, n, b.angle);
        }
        (p, across)
    }

    /// Whether a bending machine makes it lying flat: no part of it is farther out of its plane than the ends of a stirrup, that go
    /// past each other side by side.
    pub fn flat(&self) -> bool {
        let (p, across) = self.walked(&self.outside());
        let out = |n: &V3| { let s = p.iter().map(|q| dot(*q, *n)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x))); s.1 - s.0 };
        across.is_empty() || across.iter().map(out).fold(f64::INFINITY, f64::min) <= 1.5 * self.diameter
    }

    /// The shape as a drawing without a scale: points of the axis on a sheet, the sides that are much shorter than others drawn
    /// longer than they are, so that a hook of a long bar is seen.
    pub fn sketch(&self) -> Vec<[f64; 2]> {
        let sides = self.outside();
        let most = sides.iter().copied().fold(1e-9, f64::max);
        let drawn = |l: f64| (l / most).sqrt().max(0.2);
        if self.form() == "ring" {
            return (0..=24).map(|i| { let (s, c) = exact::sin_cos(PI * i as f64 / 12.0); [r3(0.5 * c), r3(0.5 * s)] }).collect();
        }
        let (p, _) = self.walked(&sides.iter().map(|l| drawn(*l)).collect::<Vec<_>>());
        // a stirrup stands on its side, not on a hook
        let long = sides.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |x| x.0);
        let along = unit(sub(p[long + 1], p[long])).unwrap_or([1.0, 0.0, 0.0]);
        let flat = |q: V3| [q[0] + 0.45 * q[2], q[1] + 0.3 * q[2]];
        let (a, up) = (flat(along), flat(cross([0.0, 0.0, 1.0], along)));
        p.iter().map(|q| { let f = flat(*q); [r3(f[0] * a[0] + f[1] * a[1]), r3(f[0] * up[0] + f[1] * up[1])] }).collect()
    }
}

/// Bars alike.
pub(super) struct Position {
    /// Its number, or the mark that the model gives it.
    pub mark: String,
    /// The mark is written in the model.
    pub given: bool,
    pub diameter: f64,
    pub steel: Option<String>,
    pub shape: Option<Shape>,
    /// How long one bar is cut: along its axis, a corner that is drawn sharp bent round the smallest mandrel; the length that
    /// the model itself says goes first.
    pub length: f64,
    /// How many bars there are, and in which elements.
    pub count: usize,
    pub of: Vec<EntityId>,
}

impl Position {
    pub fn mass(&self) -> f64 {
        super::ifc_rebar::Bars { count: self.count, diameter: self.diameter, length: self.length * self.count as f64 }.mass()
    }
}

/// All the reinforcement of a model.
#[derive(Default)]
pub(super) struct Steelwork {
    pub positions: Vec<Position>,
    /// The position of an element that is bars of one kind; a mesh has none.
    pub at: HashMap<EntityId, usize>,
    /// How many bars such an element is.
    pub bars: HashMap<EntityId, usize>,
    /// The concrete that an element lies in.
    pub host: HashMap<EntityId, EntityId>,
    /// `lower`, `upper`, `ties`, `upright` or `level`.
    pub face: HashMap<EntityId, &'static str>,
}

/// The mark that a model gives the position of a bar.
fn given(r: &Reader, id: EntityId) -> Option<String> {
    let own = || prop_text(r.m, r.schema, id, STEEL_SET, "Position").or_else(|| prop_real(r.m, r.schema, id, STEEL_SET, "Position").map(|x| format!("{x:.0}")));
    let short = |n: &String| {
        let digits = n.chars().take_while(|c| c.is_ascii_digit()).count();
        (1..=4).contains(&digits) && n.chars().count() <= digits + 1 && n.chars().skip(digits).all(char::is_alphabetic)
    };
    own().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).or_else(|| r.type_of(id).and_then(|t| name_of(r.m, r.schema, t)).map(|n| n.trim().to_string()).filter(short))
}

impl Steelwork {
    pub fn read(r: &Reader) -> Steelwork {
        let mut out = Steelwork::default();
        let ids = super::ifc_penetration::ids_of(r.m, r.schema, "IfcReinforcingElement");
        // what is alike: the mark of the model, or the diameter, the steel and the shape
        type Key = (Option<String>, i64, String, Vec<i64>);
        let mut groups: BTreeMap<Key, Position> = BTreeMap::new();
        let mut lie: Vec<(EntityId, Vec<Bar>)> = Vec::new();
        for id in ids {
            if let Some(h) = r.host(id) {
                out.host.insert(id, h);
            }
            let bars = r.rebar(id);
            let axes = r.bars.borrow_mut().of(id);
            let ([only], Some(each)) = (&bars.bars[..], bars.each) else {
                lie.extend(axes.map(|a| (id, a)));
                continue;
            };
            let shape = axes.as_ref().and_then(|a| a.first()).map(|b| Shape { diameter: only.diameter, ..Shape::of(b) });
            let mark = given(r, id);
            let mut alike = shape.as_ref().map(Shape::key).unwrap_or_default();
            // the length beside the shape: a bar whose body is not read has only that
            alike.push((each * 1000.0).round() as i64);
            let key = (mark.clone(), (only.diameter * 1e4).round() as i64, bars.steel.clone().unwrap_or_default(), alike);
            let p = groups.entry(key).or_insert_with(|| Position {
                given: mark.is_some(), mark: mark.unwrap_or_default(), diameter: only.diameter, steel: bars.steel.clone(), shape, length: each, count: 0, of: Vec::new(),
            });
            p.count += only.count;
            out.bars.insert(id, only.count);
            p.of.push(id);
            lie.extend(axes.map(|a| (id, a)));
        }
        out.positions = groups.into_values().collect();
        out.number(r);
        for (i, p) in out.positions.iter().enumerate() {
            p.of.iter().for_each(|id| { out.at.insert(*id, i); });
        }
        out.faces(r, &lie);
        out
    }

    /// The numbers of the model stay, the others go on from the highest one, and from the highest that there ever was.
    fn number(&mut self, r: &Reader) {
        let kind = |p: &Position| p.of.iter().filter_map(|id| self.host.get(id)).filter_map(|h| r.kind(*h)).filter_map(|k| KINDS.iter().position(|x| *x == k)).min().unwrap_or(KINDS.len());
        let digits = |m: &str| m.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().unwrap_or(0);
        let order: HashMap<EntityId, usize> = self.positions.iter().map(|p| (p.of[0], kind(p))).collect();
        self.positions.sort_by(|a, b| {
            (!a.given, digits(&a.mark), a.mark.as_str(), order[&a.of[0]]).cmp(&(!b.given, digits(&b.mark), b.mark.as_str(), order[&b.of[0]]))
                .then(b.diameter.total_cmp(&a.diameter)).then(b.length.total_cmp(&a.length)).then(a.of[0].cmp(&b.of[0]))
        });
        let mut last = self.positions.iter().filter(|p| p.given).map(|p| digits(&p.mark)).max().unwrap_or(0).max(last_ever(r));
        for p in self.positions.iter_mut().filter(|p| !p.given) {
            last += 1;
            p.mark = last.to_string();
        }
    }

    /// Which side of its concrete a bar lies on.
    fn faces(&mut self, r: &Reader, lie: &[(EntityId, Vec<Bar>)]) {
        let hosts: HashSet<EntityId> = self.host.values().copied().collect();
        let hosts: Vec<EntityId> = hosts.into_iter().collect();
        let middle: HashMap<EntityId, f64> = bodies(r.m, &hosts, false).iter().map(|b| (b.id, (b.lo[2] + b.hi[2]) / 2.0)).collect();
        let places: HashMap<EntityId, ifc::geometry::Transform> =
            ifc::geometry::products_world_transforms(r.m, &r.units, lie.iter().map(|l| l.0)).into_iter().filter_map(|(id, t)| Some((id, t.ok()?))).collect();
        for (id, bars) in lie {
            let (Some(b), Some(t)) = (bars.first(), places.get(id)) else { continue };
            let role = [Some(*id), r.type_of(*id)].into_iter().flatten().find_map(|x| {
                attr_enum(r.m, r.schema, x, "PredefinedType").or_else(|| attr_enum(r.m, r.schema, x, "BarRole"))
            });
            let shape = Shape::of(b);
            let tie = matches!(role.as_deref(), Some("LIGATURE" | "SHEAR" | "RING" | "PUNCHING")) || matches!(shape.form(), "stirrup" | "ring");
            // the longest straight part, in the world
            let long = b.axis.points.windows(2).max_by(|x, y| { let l = |w: &[V3]| { let d = sub(w[1], w[0]); dot(d, d) }; l(x).total_cmp(&l(y)) });
            let Some(w) = long.filter(|_| !tie) else {
                self.face.insert(*id, "ties");
                continue;
            };
            let z = |p: V3| t.basis[0][2] * p[0] + t.basis[1][2] * p[1] + t.basis[2][2] * p[2] + t.origin[2];
            let (d, za, zb) = (sub(w[1], w[0]), z(w[0]), z(w[1]));
            let steep = (zb - za).abs() / dot(d, d).sqrt().max(1e-9);
            let host = self.host.get(id);
            let lying = host.and_then(|h| r.kind(*h)).is_none_or(|k| !matches!(k, "wall" | "column" | "pile"));
            let face = match host.and_then(|h| middle.get(h)) {
                _ if steep > 0.7 => "upright",
                Some(m) if lying => if (za + zb) / 2.0 < *m { "lower" } else { "upper" },
                _ => "level",
            };
            self.face.insert(*id, face);
        }
    }
}

/// `number_rebar`: every position gets its number written into the model and keeps it from then on, whatever becomes of the
/// others. A number that this program wrote on bars which are now of several shapes stays with most of them, the others get new
/// ones; the highest number that there ever was is kept too, so that none is given twice.
pub(super) fn number_rebar(m: &mut ifc::Model, schema: &'static ifc::Schema, t: &mut super::ifc_edit::Touched) -> Result<(), super::ApiErr> {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u32>().unwrap_or(0);
    let mut edits: Vec<ifc::PropertyEdit> = Vec::new();
    let (mut fresh, mut all) = (0, 0);
    let highest = {
        let r = Reader::new(m, schema, false)?;
        let s = Steelwork::read(&r);
        let mut highest = s.positions.iter().map(|p| digits(&p.mark)).max().unwrap_or(0).max(last_ever(&r));
        let ours = |p: &Position| p.given && p.of.first().is_some_and(|id| prop_text(m, schema, *id, STEEL_SET, "Position").is_some());
        // of the shapes that have one of our numbers the most common one keeps it
        let mut keeps: HashMap<&str, usize> = HashMap::new();
        for (i, p) in s.positions.iter().enumerate().filter(|p| ours(p.1)) {
            let k = keeps.entry(p.mark.as_str()).or_insert(i);
            if s.positions[*k].count < p.count {
                *k = i;
            }
        }
        for (i, p) in s.positions.iter().enumerate() {
            all += 1;
            if p.given && (!ours(p) || keeps.get(p.mark.as_str()) == Some(&i)) {
                continue;
            }
            let mark = if p.given { highest += 1; highest.to_string() } else { p.mark.clone() };
            fresh += 1;
            edits.extend(p.of.iter().map(|id| ifc::PropertyEdit::set(*id, STEEL_SET, "Position", ifc::Value::Typed { type_name: "IFCLABEL".into(), value: Box::new(ifc::Value::Text(mark.clone().into())) })));
        }
        highest
    };
    if all == 0 {
        return Err(super::err("not_found", "the model has no reinforcing bars"));
    }
    if fresh > 0 {
        edits.extend(m.ids_of_type("IFCPROJECT").first().map(|p| ifc::PropertyEdit::set(*p, STEEL_SET, "LastPosition", ifc::Value::Typed { type_name: "IFCINTEGER".into(), value: Box::new(ifc::Value::Integer(highest as i64)) })));
        let seed = ifc::fresh_seed().map_err(|e| super::err("internal", format!("no random source for a GlobalId: {e}")))?;
        ifc::apply_property_edits(m, &edits, seed).map_err(|e| super::err("edit_failed", format!("number_rebar: {e}")))?;
    }
    t.info.insert("positions".into(), json!(all));
    t.info.insert("numbered".into(), json!(fresh));
    t.info.insert("last".into(), json!(highest));
    Ok(())
}

/// The highest number that a position of this model ever had.
fn last_ever(r: &Reader) -> u32 {
    r.m.ids_of_type("IFCPROJECT").iter().find_map(|p| prop_real(r.m, r.schema, *p, STEEL_SET, "LastPosition")).unwrap_or(0.0) as u32
}

/// The smallest radius that a bar is bent round, on its inside (SP 63.13330.2018, 10.3.33): ribbed bars 2.5 d, from 20 mm 4 d;
/// plain ones half of that.
pub(super) fn mandrel(d: f64, steel: Option<&str>) -> f64 {
    let plain = steel.is_some_and(|s| { let s = s.to_uppercase().replace('А', "A"); ["A240", "A-I ", "AI ", "SR24", "S240"].iter().any(|p| s.starts_with(p)) || s == "AI" || s == "A-I" });
    d * match (plain, d < 0.0195) {
        (true, true) => 1.25,
        (true, false) => 2.0,
        (false, true) => 2.5,
        (false, false) => 4.0,
    }
}

impl Position {
    /// The position for a reply.
    pub fn json(&self) -> J {
        let mm = |v: Vec<f64>| v.into_iter().map(|x| (x * 1000.0).round()).collect::<Vec<_>>();
        let mut out = json!({
            "mark": self.mark, "given": self.given, "diameter": (self.diameter * 1e4).round() / 1e4, "steel": self.steel,
            "length": r3(self.length), "count": self.count, "total": r3(self.length * self.count as f64), "mass": r3(self.mass()),
        });
        if let Some(s) = &self.shape {
            let form = s.form();
            out["form"] = json!(form);
            // bent bars are dimensioned over their outer faces, stirrups between the inner ones
            let inside = matches!(form, "stirrup" | "ring");
            out["sides"] = json!(mm(if inside { s.inside() } else { s.outside() }));
            out["inside"] = json!(inside);
            out["angles"] = json!(s.bends.iter().map(|b| b.angle.to_degrees().round()).collect::<Vec<_>>());
            out["sketch"] = json!(s.sketch());
        }
        out
    }
}

impl IfcDoc {
    pub(super) fn steelwork(&self) -> Result<&Steelwork, super::ApiErr> {
        if let Some(s) = self.steel.get() {
            return Ok(s);
        }
        let r = Reader::new(&self.model, self.schema, false)?;
        Ok(self.steel.get_or_init(|| std::sync::Arc::new(Steelwork::read(&r))))
    }

    /// The bars of the scene by their diameter, steel, position or side of the concrete: the rows in the order of a legend,
    /// and the row of every element.
    pub(super) fn look_rebar(&self, of: &str) -> Result<(Vec<String>, Vec<Option<usize>>), super::ApiErr> {
        let s = self.steelwork()?;
        let r = Reader::new(&self.model, self.schema, false)?;
        // the place in the order, and the word
        let word = |id: EntityId| -> Option<(i64, String)> {
            if !is_a(&self.model, self.schema, id, "IfcReinforcingElement") {
                return None;
            }
            let p = s.at.get(&id);
            Some(match of {
                "diameter" => {
                    let d = p.map(|p| s.positions[*p].diameter).or_else(|| r.rebar(id).bars.first().map(|b| b.diameter))?;
                    let d = (d * 1e4).round();
                    (d as i64, format!("{} mm", d / 10.0))
                }
                "steel" => (0, p.map_or_else(|| r.rebar(id).steel, |p| s.positions[*p].steel.clone())?),
                "position" => p.map_or((i64::MAX, self.class_name(&self.model.get(id)?.type_name)), |p| (*p as i64, s.positions[*p].mark.clone())),
                _ => {
                    let f = s.face.get(&id)?;
                    (FACES.iter().position(|x| x == f)? as i64, f.to_string())
                }
            })
        };
        if !["diameter", "steel", "position", "face"].contains(&of) {
            return Err(super::err("bad_args", format!("color_by rebar: {of:?} is none of diameter, steel, position, face")));
        }
        let words: Vec<Option<(i64, String)>> = self.render_scene().infos.iter().map(|i| word(EntityId(i.entity))).collect();
        let rows: Vec<&(i64, String)> = words.iter().flatten().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let at: HashMap<&(i64, String), usize> = rows.iter().enumerate().map(|(i, w)| (*w, i)).collect();
        Ok((rows.iter().map(|w| w.1.clone()).collect(), words.iter().map(|w| w.as_ref().map(|w| at[w])).collect()))
    }

    /// `rebar`: the positions of the model with their shapes, and how much steel lies in what; with the `guid` of a bar its
    /// position and who has the same one, with that of an element the bars that lie in it.
    pub(super) fn op_rebar(&self, v: &J) -> Result<J, super::ApiErr> {
        let s = self.steelwork()?;
        let g = |id: &EntityId| guid(&self.model, self.schema, *id);
        let list = |ids: &[EntityId]| ids.iter().filter_map(g).collect::<Vec<_>>();
        let host = |h: EntityId| json!({"guid": g(&h), "name": self.name_of(h), "class": self.model.get(h).map(|e| self.class_name(&e.type_name)), "storey": self.storey_of(h).and_then(|s| self.name_of(s))});
        if v.get("guid").is_some() || v.get("id").is_some() {
            let id = self.resolve(v)?;
            if !is_a(&self.model, self.schema, id, "IfcReinforcingElement") {
                let mut of: Vec<EntityId> = s.host.iter().filter(|(_, h)| **h == id).map(|(b, _)| *b).collect();
                of.sort();
                let mut rows: BTreeMap<usize, usize> = BTreeMap::new();
                of.iter().filter_map(|b| s.at.get(b)).for_each(|p| *rows.entry(*p).or_insert(0) += 1);
                let positions: Vec<J> = rows.iter().map(|(p, n)| json!({"mark": s.positions[*p].mark, "elements": n})).collect();
                return Ok(json!({"host": host(id), "bars": list(&of), "positions": positions}));
            }
            let mut out = json!({"guid": g(&id), "face": s.face.get(&id)});
            if let Some(p) = s.at.get(&id) {
                out["position"] = s.positions[*p].json();
                out["same"] = json!(list(&s.positions[*p].of));
            }
            if super::ifc_lay_rebar::by_program(&self.model, self.schema, id) {
                out["laid"] = json!(true);
                out["frozen"] = json!(super::ifc_lay_rebar::frozen(&self.model, self.schema, id));
            }
            if let Some(h) = s.host.get(&id) {
                let mut near: Vec<EntityId> = s.host.iter().filter(|(_, x)| *x == h).map(|(b, _)| *b).collect();
                near.sort();
                out["host"] = host(*h);
                out["together"] = json!(list(&near));
            }
            return Ok(out);
        }
        let mut hosts: BTreeMap<EntityId, (usize, f64)> = BTreeMap::new();
        for p in &s.positions {
            let one = p.mass() / p.count.max(1) as f64;
            for id in &p.of {
                if let Some(h) = s.host.get(id) {
                    let e = hosts.entry(*h).or_insert((0, 0.0));
                    let n = s.bars.get(id).copied().unwrap_or(1);
                    e.0 += n;
                    e.1 += one * n as f64;
                }
            }
        }
        let hosts: Vec<J> = hosts.iter().map(|(h, (n, kg))| { let mut x = host(*h); x["count"] = json!(n); x["mass"] = json!(r3(*kg)); x }).collect();
        Ok(json!({
            "positions": s.positions.iter().map(Position::json).collect::<Vec<_>>(),
            "count": s.positions.iter().map(|p| p.count).sum::<usize>(),
            "mass": r3(s.positions.iter().map(Position::mass).sum()),
            "in": hosts,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(points: &[V3], bend: f64, d: f64) -> Bar {
        let axis = Line { points: points.to_vec(), length: 0.0, arcs: Vec::new() };
        Bar { axis: if bend > 0.0 { axis.rounded(bend).expect("it fits") } else { axis }, radius: d / 2.0, sharp: false }
    }

    fn mm(v: Vec<f64>) -> Vec<i64> {
        v.into_iter().map(|x| (x * 1000.0).round() as i64).collect()
    }

    #[test]
    fn a_bent_bar_is_measured_over_its_outer_faces_and_cut_along_its_axis() {
        // 20 mm, sides of 4000 and 400 over the outer faces: the axis lies 10 mm inside of them
        let l = |r: f64| Shape::of(&bar(&[[0.0; 3], [3.99, 0.0, 0.0], [3.99, 0.39, 0.0]], r, 0.02));
        for r in [0.0, 0.09] {
            let s = l(r);
            assert_eq!((s.form(), mm(s.outside())), ("angle", vec![4000, 400]), "{s:?}");
            // SP 63.13330.2018, 10.3.33: eight diameters of the mandrel from 20 mm on
            assert_eq!((s.length(mandrel(0.02, Some("A500C"))) * 1000.0).round(), 4341.0);
        }
        assert_eq!([mandrel(0.012, Some("A500C")), mandrel(0.02, Some("А240")), mandrel(0.008, Some("A-I"))].map(|x| (x * 1e4).round()), [300.0, 400.0, 100.0]);
    }

    #[test]
    fn a_stirrup_is_measured_between_its_inner_faces() {
        // 300 by 400 mm outside, of 8 mm, with hooks turned in by 135 degrees
        let (a, b, h) = (0.292, 0.392, 0.06);
        let p = [[h, h, 0.0], [0.0; 3], [a, 0.0, 0.0], [a, b, 0.0], [0.0, b, 0.0], [0.0; 3], [h, h, 0.0]];
        let s = Shape::of(&bar(&p, 0.0, 0.008));
        assert_eq!((s.form(), &mm(s.inside())[1..5]), ("stirrup", &[284, 384, 284, 384][..]), "{s:?}");
        // drawn without hooks it is the same rectangle
        let s = Shape::of(&bar(&[[0.0; 3], [a, 0.0, 0.0], [a, b, 0.0], [0.0, b, 0.0], [0.0; 3]], 0.0, 0.008));
        assert_eq!((s.form(), mm(s.inside())), ("stirrup", vec![284, 384, 284, 384]), "{s:?}");
    }

    #[test]
    fn a_shape_is_the_same_from_both_ends_and_a_bend_of_chords_is_a_bend() {
        let there = [[0.0; 3], [0.0, 0.3, 0.0], [2.0, 0.3, 0.0], [2.0, 0.0, 0.0]];
        let mut back = there;
        back.reverse();
        let (x, y) = (Shape::of(&bar(&there, 0.05, 0.016)), Shape::of(&bar(&back, 0.05, 0.016)));
        assert_eq!((x.form(), x.key()), ("u", y.key()));
        // the same bar with its bends drawn as rows of short straight parts
        let round = there_rounded(&there);
        let z = Shape::of(&Bar { axis: Line { points: round, length: 0.0, arcs: Vec::new() }, radius: 0.008, sharp: false });
        assert_eq!((z.form(), z.bends.len(), mm(z.outside())), ("u", 2, mm(x.outside())), "{z:?}");
        assert!((z.bends[0].radius - 0.05).abs() < 0.001 && (z.bends[0].angle - PI / 2.0).abs() < 0.001, "{z:?}");
        // turned out of its plane it is another one
        let out = Shape::of(&bar(&[[0.0; 3], [0.0, 0.3, 0.0], [2.0, 0.3, 0.0], [2.0, 0.3, 0.3]], 0.05, 0.016));
        assert_eq!(out.form(), "bent");
        assert_ne!(out.key(), x.key());
    }

    fn there_rounded(p: &[V3]) -> Vec<V3> {
        bar(p, 0.05, 0.016).axis.points
    }
}
