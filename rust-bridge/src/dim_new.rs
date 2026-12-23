// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! New dimensions, and dimensions that go somewhere else.
//!
//! A dimension is made of what was touched: of a line it is its length, of a circle the diameter, of an arc the radius, of
//! two lines the angle between them or, when they are parallel, how far they are apart, of two circles the distance of their
//! middles. `kind` asks for another one: the size of a slanted line across or up, the length of an arc.
use acadrust::document::CadDocument;
use acadrust::entities::{
    Dimension, DimensionAligned, DimensionAngular3Pt, DimensionArc, DimensionBase, DimensionDiameter, DimensionLinear, DimensionRadius,
    DimensionType, EntityType,
};
use acadrust::types::{Handle, Transform, Vector3};
use serde_json::{json, Value};

use crate::dim_build::{self, Part, Style};
use crate::draw_ops::parse_handle;
use crate::ifc_doc::ApiErr;
use crate::modify::{number, point, Held};
use crate::plane_curves::{add, cross, dist, dot, left, lerp, mul, polar, sub, unit, Curve, P};
use crate::refusal::Refusal;

/// Two lines whose directions differ by less than this (about a twentieth of a degree) are parallel.
const PARALLEL: f64 = 1e-3;

fn bad(reason: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).into()
}

fn v3(p: P) -> Vector3 {
    Vector3::new(p[0], p[1], 0.0)
}

/// A piece of an object that was touched, and where.
struct Touch {
    c: Curve,
    at: P,
}

/// What `of` names: `[{"h": handle, "at": [x, y]}]`, one or two of them; `at` says which piece of a polyline.
fn touched(doc: &CadDocument, g: &Value) -> Result<Option<Vec<Touch>>, ApiErr> {
    let Some(list) = g.get("of").and_then(|x| x.as_array()) else { return Ok(None) };
    if list.is_empty() || list.len() > 2 {
        return Err(bad("bad_of", "\"of\" names one or two objects"));
    }
    let one = |v: &Value| {
        let h = parse_handle(v.get("h").and_then(|x| x.as_str()).unwrap_or_default())?;
        if doc.get_entity(h).is_none() {
            return Err(("not_found".to_string(), format!("no entity with handle {}", v["h"])));
        }
        let held = Held::of(doc, h).ok_or_else(|| bad("not_a_line", "a dimension is made of lines, polylines, arcs and circles"))?;
        let at = point(v, "at")?.unwrap_or_else(|| held.o.at(0.5 * held.o.pieces()));
        let (s, _) = held.o.nearest(at);
        Ok(Touch { c: held.o.curves[held.o.on(s).0].clone(), at: held.o.at(s) })
    };
    list.iter().map(one).collect::<Result<Vec<_>, _>>().map(Some)
}

/// A dimension between two points: along them, across or up, its line through `at`.
fn between(a: P, b: P, kind: &str, at: P) -> Result<Dimension, ApiErr> {
    if dist(a, b) == 0.0 {
        return Err(bad("same_point", "a dimension needs two different points"));
    }
    let tell = |base: &mut DimensionBase, line: Vector3, middle: P| {
        base.definition_point = line;
        base.text_middle_point = v3(middle);
    };
    if kind == "aligned" {
        let aside = mul(left(unit(sub(b, a))), dot(sub(at, a), left(unit(sub(b, a)))));
        let mut d = DimensionAligned::new(v3(a), v3(b));
        d.definition_point = v3(add(b, aside));
        tell(&mut d.base, d.definition_point, add(lerp(a, b, 0.5), aside));
        return Ok(Dimension::Aligned(d));
    }
    let across = kind == "horizontal";
    let mut d = if across { DimensionLinear::horizontal(v3(a), v3(b)) } else { DimensionLinear::vertical(v3(a), v3(b)) };
    let (size, line, mid) = if across {
        ((b[0] - a[0]).abs(), [b[0], at[1]], [(a[0] + b[0]) / 2.0, at[1]])
    } else {
        ((b[1] - a[1]).abs(), [at[0], b[1]], [at[0], (a[1] + b[1]) / 2.0])
    };
    if size == 0.0 {
        return Err(bad("same_point", "the two points are at one height, or one over the other"));
    }
    d.base.actual_measurement = size;
    d.definition_point = v3(line);
    tell(&mut d.base, d.definition_point, mid);
    Ok(Dimension::Linear(d))
}

/// The direction from the middle of an arc to `at`, or to the end of the arc that is nearer when it is not there.
fn on_arc(c: &Curve, at: P) -> P {
    let Curve::Arc { c: m, r, a0, sweep } = c else { return at };
    let tau = std::f64::consts::TAU;
    let v = sub(at, *m);
    let a = v[1].atan2(v[0]);
    let (from, sweep) = if *sweep > 0.0 { (*a0, *sweep) } else { (a0 + sweep, -sweep) };
    let past = (a - from).rem_euclid(tau);
    let a = if past <= sweep || sweep >= tau - 1e-9 {
        a
    } else if past - sweep < tau - past {
        from + sweep
    } else {
        from
    };
    polar(*m, *r, a)
}

fn of_angle(v: P, p: P, q: P, at: P) -> Dimension {
    let mut d = DimensionAngular3Pt::new(v3(v), v3(p), v3(q));
    d.definition_point = v3(at);
    d.base.definition_point = d.definition_point;
    let mut d = Dimension::Angular3Pt(d);
    if let Some(a) = dim_build::angle_of(&d) {
        let mid = polar(a.corner, a.r, a.from + a.sweep / 2.0);
        // some programs measure from the first point to the second, counter-clockwise, wherever the bent line is
        if let Dimension::Angular3Pt(x) = &mut d {
            (x.first_point, x.second_point) = (v3(a.ends[0]), v3(a.ends[1]));
        }
        let base = d.base_mut();
        base.actual_measurement = a.sweep;
        base.text_middle_point = v3(mid);
    }
    d
}

/// The angle of two lines that `at` lies in, measured from the ends of the lines that are on its side.
fn of_lines(a: (P, P), b: (P, P), at: P) -> Result<Dimension, ApiErr> {
    let (u, w) = (unit(sub(a.1, a.0)), unit(sub(b.1, b.0)));
    let den = cross(u, w);
    let c = add(a.0, mul(u, cross(sub(b.0, a.0), w) / den));
    let x = sub(at, c);
    if dist(at, c) == 0.0 {
        return Err(bad("no_place", "\"at\" lies on the corner itself"));
    }
    let side = |line: (P, P), dir: P, k: f64| {
        let dir = mul(dir, if k < 0.0 { -1.0 } else { 1.0 });
        let far = [line.0, line.1].into_iter().max_by(|p, q| dot(sub(*p, c), dir).total_cmp(&dot(sub(*q, c), dir))).unwrap_or(line.0);
        // a line that ends at the other side of the corner is measured from the corner on
        if dot(sub(far, c), dir) > 1e-9 * dist(line.0, line.1) { far } else { add(c, mul(dir, 1e-3 * dist(line.0, line.1))) }
    };
    Ok(of_angle(c, side(a, u, cross(x, w) / den), side(b, w, cross(u, x) / den), at))
}

fn of_arc(c: &Curve, at: P) -> Result<Dimension, ApiErr> {
    let Curve::Arc { c: m, r, a0, sweep } = c else { return Err(bad("not_an_arc", "only an arc has a length of its bend")) };
    if sweep.abs() >= std::f64::consts::TAU - 1e-9 {
        return Err(bad("not_an_arc", "a whole circle has no ends to measure between"));
    }
    let (from, sweep) = if *sweep > 0.0 { (*a0, *sweep) } else { (a0 + sweep, -sweep) };
    let on = dist(at, *m);
    let mut d = DimensionArc { base: DimensionBase::new(DimensionType::ArcLength), ..DimensionArc::default() };
    d.center_point = v3(*m);
    d.first_extension_point = v3(polar(*m, *r, from));
    d.second_extension_point = v3(polar(*m, *r, from + sweep));
    d.definition_point = v3(polar(*m, on, from + sweep / 2.0));
    (d.arc_start_parameter, d.arc_end_parameter) = (from, from + sweep);
    d.base.definition_point = d.definition_point;
    d.base.actual_measurement = r * sweep;
    d.base.text_middle_point = d.definition_point;
    Ok(Dimension::Arc(d))
}

/// A radius or a diameter, its number where the finger is.
fn round(c: &Curve, whole: bool, at: P) -> Result<Dimension, ApiErr> {
    let Curve::Arc { c: m, r, .. } = c else { return Err(bad("not_an_arc", "a radius is measured on an arc or a circle")) };
    if dist(at, *m) == 0.0 {
        return Err(bad("no_place", "\"at\" lies in the middle of the circle: the line has no direction"));
    }
    let p = on_arc(c, at);
    let u = unit(sub(p, *m));
    let mut d = if whole {
        Dimension::Diameter(DimensionDiameter::new(v3(p), v3(sub(*m, mul(u, *r)))))
    } else {
        Dimension::Radius(DimensionRadius::new(v3(*m), v3(p)))
    };
    let base = d.base_mut();
    base.definition_point = v3(if whole { sub(*m, mul(u, *r)) } else { *m });
    base.text_middle_point = v3(add(*m, mul(u, dot(sub(at, *m), u))));
    base.text_user_positioned = true;
    Ok(d)
}

/// The dimension that `geom` asks for with `of` and `at`, and what kind it is.
fn asked(doc: &CadDocument, g: &Value) -> Result<(Dimension, &'static str), ApiErr> {
    let of = touched(doc, g)?.ok_or_else(|| bad("missing", "\"of\" names what to measure"))?;
    let at = point(g, "at")?.ok_or_else(|| bad("missing", "\"at\": [x, y] is where the dimension stands"))?;
    let kind = g.get("kind").and_then(|x| x.as_str());
    let straight = |a: P, b: P| {
        let kind = match kind {
            Some("horizontal") => "horizontal",
            Some("vertical") => "vertical",
            _ => "aligned",
        };
        between(a, b, kind, at).map(|d| (d, kind))
    };
    let parallel = |u: P, w: P| cross(unit(u), unit(w)).abs() < PARALLEL;
    // the foot of `p` on a line without ends
    let foot = |p: P, (a, b): (P, P)| add(a, mul(unit(sub(b, a)), dot(sub(p, a), unit(sub(b, a)))));
    match &of[..] {
        [Touch { c: Curve::Seg { a, b }, .. }] => straight(*a, *b),
        [Touch { c: c @ Curve::Arc { sweep, .. }, .. }] => match kind {
            Some("arc") => Ok((of_arc(c, at)?, "arc")),
            Some("diameter") => Ok((round(c, true, at)?, "diameter")),
            Some("radius") => Ok((round(c, false, at)?, "radius")),
            _ if sweep.abs() >= std::f64::consts::TAU - 1e-9 => Ok((round(c, true, at)?, "diameter")),
            _ => Ok((round(c, false, at)?, "radius")),
        },
        [Touch { c: Curve::Seg { a, b }, at: p }, Touch { c: Curve::Seg { a: c, b: d }, .. }] => {
            if parallel(sub(*b, *a), sub(*d, *c)) {
                return straight(*p, foot(*p, (*c, *d)));
            }
            Ok((of_lines((*a, *b), (*c, *d), at)?, "angle"))
        }
        [Touch { c: Curve::Seg { a, b }, .. }, Touch { c: Curve::Arc { c, .. }, .. }] | [Touch { c: Curve::Arc { c, .. }, .. }, Touch { c: Curve::Seg { a, b }, .. }] => {
            straight(foot(*c, (*a, *b)), *c)
        }
        [Touch { c: Curve::Arc { c, .. }, .. }, Touch { c: Curve::Arc { c: d, .. }, .. }] => straight(*c, *d),
        _ => Err(bad("not_a_line", "a dimension is made of lines, arcs and circles")),
    }
}

/// A dimension of a kind that is given by its points: a radius or a diameter by `center` and `radius`, an angle by `vertex`, `p1`
/// and `p2`, an arc by `center`, `radius`, `a0` and `a1` (degrees); `at` is where it stands. `None`: `geom` names another kind.
pub(crate) fn by_points(g: &Value) -> Result<Option<Dimension>, ApiErr> {
    let kind = g.get("kind").and_then(|x| x.as_str()).unwrap_or_default();
    if !matches!(kind, "radius" | "diameter" | "angle" | "arc") {
        return Ok(None);
    }
    let need = |k: &str| point(g, k)?.ok_or_else(|| bad("missing", format!("a dimension of the kind {kind} needs \"{k}\": [x, y]")));
    let at = need("at")?;
    if kind == "angle" {
        let (v, p, q) = (need("vertex")?, need("p1")?, need("p2")?);
        if dist(v, p) == 0.0 || dist(v, q) == 0.0 || dist(v, at) == 0.0 {
            return Err(bad("same_point", "\"p1\", \"p2\" and \"at\" are not at the corner"));
        }
        return Ok(Some(of_angle(v, p, q, at)));
    }
    let r = number(g, "radius")?.filter(|r| *r > 0.0).ok_or_else(|| bad("missing", "\"radius\" is above zero"))?;
    let c = need("center")?;
    if kind != "arc" {
        return round(&Curve::full_circle(c, r), kind == "diameter", at).map(Some);
    }
    let angle = |k: &str| Ok::<f64, ApiErr>(number(g, k)?.ok_or_else(|| bad("missing", format!("\"{k}\" is an angle in degrees")))?.to_radians());
    let (a0, a1) = (angle("a0")?, angle("a1")?);
    let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
    if sweep < 1e-9 {
        return Err(bad("same_point", "\"a0\" and \"a1\" differ"));
    }
    of_arc(&Curve::Arc { c, r, a0, sweep }, at).map(Some)
}

/// The dimension of what was touched (`of`), or `None` when `geom` gives points.
pub(crate) fn of_objects(doc: &CadDocument, g: &Value) -> Result<Option<Dimension>, ApiErr> {
    if g.get("of").is_none_or(Value::is_null) {
        return Ok(None);
    }
    let (mut d, _) = asked(doc, g)?;
    if let Some(t) = g.get("text").and_then(|x| x.as_str()) {
        d.base_mut().set_text_override(Some(t.to_string()));
    }
    Ok(Some(d))
}

/// How large a dimension is on the sheet: by this its letters are chosen.
fn extent(d: &Dimension) -> f64 {
    match d {
        Dimension::Radius(x) => 2.0 * x.measurement(),
        Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_) => dim_build::angle_of(d).map_or(1.0, |a| a.r * a.sweep.clamp(0.5, 2.0)),
        _ => d.measurement(),
    }
}

/// The style for a new dimension: the one that most dimensions of the drawing have, when its letters are neither lost beside
/// this one nor larger than it, so that a row of dimensions looks alike; otherwise one by its size.
fn style_name(doc: &CadDocument, d: &Dimension) -> Option<String> {
    let mut count: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for e in doc.model_space_entities() {
        if let EntityType::Dimension(x) = e {
            *count.entry(x.base().style_name.as_str()).or_default() += 1;
        }
    }
    let size = extent(d);
    let fits = |name: &str| {
        doc.dim_styles.get(name).is_some() && {
            let st = Style::of(doc, name);
            (size / 500.0..=size / 3.0).contains(&(st.txt * st.scale))
        }
    };
    count.into_iter().filter(|(n, _)| fits(n)).max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|(n, _)| n.to_string())
}

/// Gives a new dimension the look of the drawing that it comes into.
pub(crate) fn dress(doc: &mut CadDocument, d: &mut Dimension) {
    let style = style_name(doc, d).unwrap_or_else(|| dim_build::sized_style(doc, extent(d)));
    lift(d, &Style::of(doc, &style));
    d.base_mut().style_name = style;
}

/// The number of a radius was put on its line, where the finger is: it stands over the line.
fn lift(d: &mut Dimension, st: &Style) {
    let (p, q) = match d {
        Dimension::Radius(x) => (x.angle_vertex, x.definition_point),
        Dimension::Diameter(x) => (x.definition_point, x.angle_vertex),
        _ => return,
    };
    let w = unit([q.x - p.x, q.y - p.y]);
    let up = if w[0] > 1e-9 || (w[0].abs() <= 1e-9 && w[1] > 0.0) { left(w) } else { mul(left(w), -1.0) };
    let by = mul(up, (st.gap + st.txt / 2.0) * st.scale);
    let at = &mut d.base_mut().text_middle_point;
    (at.x, at.y) = (at.x + by[0], at.y + by[1]);
}

/// `preview` of a new dimension: the lines and the text that it would have, its number and its kind.
pub(crate) fn preview(doc: &CadDocument, g: &Value) -> Result<Value, ApiErr> {
    let (mut d, kind) = asked(doc, g)?;
    if let Some(t) = g.get("text").and_then(|x| x.as_str()) {
        d.base_mut().set_text_override(Some(t.to_string()));
    }
    let style = match style_name(doc, &d) {
        Some(name) => Style::of(doc, &name),
        None => Style::from(&dim_build::style_for(extent(&d))),
    };
    lift(&mut d, &style);
    let mut text = String::new();
    let mut come = Vec::new();
    for p in dim_build::parts(&d, &style).unwrap_or_default() {
        come.push(match p {
            Part::Line(l) => json!({"k": "line", "p": [l[0], l[1], l[3], l[4]]}),
            Part::Poly(p, closed) => json!({"k": "poly", "p": p.chunks_exact(3).flat_map(|c| [c[0], c[1]]).collect::<Vec<_>>(), "closed": closed}),
            Part::Arc { c, r, a0, a1 } => json!({"k": "arc", "c": [c[0], c[1]], "r": r, "a0": a0, "a1": a1}),
            Part::Text { p, s, h, rot, w } => {
                text.clone_from(&s);
                json!({"k": "text", "p": [p[0], p[1]], "s": s, "h": h, "rot": rot, "w": w})
            }
        });
    }
    let measure = if kind == "angle" { d.measurement().to_degrees() } else { d.measurement() };
    Ok(json!({"kind": kind, "text": text, "measure": measure, "come": come, "gone": []}))
}

/// How the finished drawing of a dimension follows its points.
pub(crate) enum Follow {
    /// As it is, carried or turned.
    With(Transform),
    /// Its numbers or its letters would be wrong: it is drawn anew.
    Anew,
}

/// A dimension that came with its drawing (`*D12`) keeps the lines of it in the coordinates of the sheet. When its points have
/// gone somewhere else, the lines go after them, into a drawing of its own: the old one may be shown by another dimension.
pub(crate) fn follow(doc: &mut CadDocument, h: Handle, how: &Follow) {
    let Some(EntityType::Dimension(d)) = doc.get_entity(h) else { return };
    let old = d.base().block_name.clone();
    let Some(list) = doc.block_records.get(old.trim()).map(|r| r.entity_handles.clone()) else {
        if let (Follow::Anew, Some(EntityType::Dimension(d))) = (how, doc.get_entity_mut(h)) {
            dim_build::measured_anew(d);
        }
        return;
    };
    let new = match how {
        Follow::Anew => None,
        Follow::With(t) => {
            let parts = list.iter().filter_map(|h| doc.get_entity(*h)).map(|e| {
                let mut e = e.clone();
                e.as_entity_mut().apply_transform(t);
                e
            });
            let parts: Vec<EntityType> = parts.collect();
            dim_build::own_block(doc, dim_build::free_number(doc), parts)
        }
    };
    if let Some(EntityType::Dimension(d)) = doc.get_entity_mut(h) {
        match new {
            Some(name) => d.base_mut().block_name = name,
            None => dim_build::measured_anew(d),
        }
    }
}
